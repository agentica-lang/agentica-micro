//! Vulkan Canvas backend: the program's `Canvas` words on a
//! `SurfaceView`, behind the `Canvas.vulkan(true)` opt-in.
//!
//! Decision (card #1946, kept): hand FFI to the NDK `libvulkan.so`,
//! no new dependency (`ash` was rejected for one swapchain).
//! `unsafe` lives only here, in `vulkan/renderer/scene.rs` and in `jni.rs`.
//!
//! `gpu.rs` decodes a frame's words into one batch of triangles —
//! rects (rounded ones fanned), circles, lines with round caps,
//! polygons by ear-clipping, and textured sprite quads with their
//! atlas rect, rotation and tint — plus the frame's texts for the
//! Java HUD overlay. No glyphs are drawn here; text keeps the
//! spike's HUD path. A frame this backend refuses (a tree, an
//! unknown or truncated word, a crossed polygon, a sprite whose
//! image is not held, or one past the vertex cap) is never taken:
//! the mode turns off and the untouched Java painter draws it.
//! Anything failing at runtime — no Vulkan, no graphics+present
//! queue family, no usable format, a lost surface, a texture that
//! will not upload — does the same, so the Canvas demo is always
//! the fallback.
//!
//! The meshes of `Scene` are drawn first, under all of that, by
//! `renderer/scene.rs`: only a frame that has some pays for them.
//!
//! One physical device, its first graphics queue family (present
//! support rechecked against the surface). One frame in flight:
//! the fence is waited before the command and vertex buffers or a
//! cached texture are reused or evicted. The renderer takes a frame
//! only after it decoded and textured it, one at a time; until then
//! it fills the one place of the surface, so a program that draws
//! faster waits in its next `present`.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

#[cfg_attr(not(target_os = "android"), allow(unused_imports))]
pub(crate) use crate::gpu::{Batch, HUD_BYTES, HudText, Vertex};

/// The run the frames belong to: bumped by `reset` before a new run
/// begins, so a renderer of an old run can never take its frames, even
/// if a command of theirs is still queued or timed out.
static SESSION: AtomicU64 = AtomicU64::new(0);

/// Every `Canvas.vulkan` call takes the next token. A timed-out or
/// superseded `true` request carries a stale token and must never
/// activate later: the renderer checks the token before answering and
/// again after preparing, and the caller bumps it (and queues an off)
/// when its wait times out.
static SET_TOKEN: AtomicU64 = AtomicU64::new(0);

fn next_set_token() -> u64 {
    SET_TOKEN.fetch_add(1, Ordering::SeqCst) + 1
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn set_token_current(token: u64) -> bool {
    token == SET_TOKEN.load(Ordering::SeqCst)
}

/// Swapchain usage and vertex-buffer usage (pinned NDK values).
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) const USAGE_COLOR_ATTACHMENT: u32 = 0x10;

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) const USAGE_VERTEX_BUFFER: u32 = 0x80;

/// Component mapping for texture image views: `IDENTITY` (0) for
/// every channel. The swizzle enum is IDENTITY=0, ZERO=1, ONE=2,
/// R=3, G=4, B=5, A=6 — writing [0, 1, 2, 3] thinking R, G, B, A
/// zeroes G and forces B to 1.0 on every sampled texel.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) const TEXTURE_COMPONENTS: [i32; 4] = [0, 0, 0, 0];

/// Picks a surface format as (format, color space). The Canvas words
/// already hold sRGB bytes, so UNORM with the SRGB_NONLINEAR color
/// space wins: an SRGB format would convert them a second time. A
/// lone UNDEFINED format is a wildcard and is answered before any
/// search can shadow it; `None` means no usable format (fallback).
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn choose_format(formats: &[(i32, i32)]) -> Option<(i32, i32)> {
    const UNDEFINED: i32 = 0;
    const SRGB_NONLINEAR: i32 = 0;
    const B8_UNORM: i32 = 44;
    if formats.len() == 1 && formats[0].0 == UNDEFINED {
        return Some((B8_UNORM, SRGB_NONLINEAR));
    }
    // Only UNORM with SRGB_NONLINEAR: an *_SRGB format is never a
    // silent last resort; it would convert the bytes a second time.
    for want in [44, 37] {
        if let Some(found) = formats
            .iter()
            .find(|f| f.0 == want && f.1 == SRGB_NONLINEAR)
        {
            return Some(*found);
        }
    }
    None
}

/// How one draw ended, classified where the result is read so the
/// policy can be tested without a device.
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) enum DrawOutcome {
    /// Presented, and the fence settled: sync objects may be reused.
    Presented,
    /// Presented, but the swapchain should be rebuilt next frame.
    PresentedRecreate,
    /// Nothing was acquired or submitted: try again next frame.
    Skip,
    /// The swapchain is gone: rebuild swapchain and sync objects.
    Recreate,
    /// Anything else: stop here and let the Java painter take over.
    Fallback,
}

/// `vkAcquireNextImageKHR` results: 0 ok, 1 not ready, 2 timeout,
/// 1000001003 suboptimal (still usable), -1000001004 out of date.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn classify_acquire(result: i32) -> DrawOutcome {
    match result {
        0 => DrawOutcome::Presented,
        1 | 2 => DrawOutcome::Skip,
        1000001003 => DrawOutcome::PresentedRecreate,
        -1000001004 => DrawOutcome::Recreate,
        _ => DrawOutcome::Fallback,
    }
}

/// `vkQueuePresentKHR` results, as `classify_acquire`.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn classify_present(result: i32, suboptimal_acquired: bool) -> DrawOutcome {
    match result {
        0 if suboptimal_acquired => DrawOutcome::PresentedRecreate,
        0 => DrawOutcome::Presented,
        1000001003 => DrawOutcome::PresentedRecreate,
        -1000001004 => DrawOutcome::Recreate,
        _ => DrawOutcome::Fallback,
    }
}

/// Whether the GPU path is on: frames are taken here, not by Java.
static ACTIVE: AtomicBool = AtomicBool::new(false);

/// Whether the program asked for the GPU path and it was not lost: `ACTIVE`,
/// and also while a hidden app has no window.
static WANTED: AtomicBool = AtomicBool::new(false);

/// The last successfully presented frame's texts, one line each as
/// `x y size anchor color text` (dp, color `0xAARRGGBB`):
/// `gpuHud` hands it to the transparent Java view over the surface,
/// which draws only these texts there, at their places and colors:
/// the header's panel and chevron are shapes in the frame itself
/// now, drawn by Vulkan geometry like everything else.
/// Set only on a presented outcome; cleared on fallback, on
/// `Canvas.vulkan(false)`, on a new run, and when the render
/// thread ends, so no stale HUD survives leaving the case.
/// The run number travels with it: `reset` bumps it under this
/// lock, and a render thread that drew across the reset finds
/// its session stale under the same lock and writes nothing.
static HUD: Mutex<(u64, String)> = Mutex::new((0, String::new()));

fn lock_hud() -> std::sync::MutexGuard<'static, (u64, String)> {
    HUD.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Adopts `session` (the run `reset` just numbered) with no text.
fn reset_hud(session: u64) {
    *lock_hud() = (session, String::new());
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn set_hud(texts: &[HudText], session: u64) {
    // Only complete lines: a text that would pass the budget, and
    // every one after it, is left out whole, never cut mid-line.
    let mut hud = String::new();
    for text in texts {
        let clean: String = text
            .text
            .chars()
            .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
            .collect();
        let line = format!(
            "{} {} {} {} {} {}\n",
            text.x, text.y, text.size, text.anchor, text.color as i32, clean
        );
        if hud.len() + line.len() > HUD_BYTES {
            break;
        }
        hud.push_str(&line);
    }
    let mut guard = lock_hud();
    if guard.0 == session {
        guard.1 = hud;
    }
}

fn clear_hud() {
    lock_hud().1.clear();
}

/// The HUD text for Java, or empty when the GPU path is off.
pub(crate) fn hud() -> String {
    if active() {
        lock_hud().1.clone()
    } else {
        String::new()
    }
}

/// Turns the GPU path on or off at the program's request (`Canvas.vulkan`).
/// `true` is answered only once a renderer runs and its probe passed; a
/// failure later is silent and the Java painter resumes by itself. This
/// never spawns the renderer: the window that arrives from JNI does
/// (the only `&'static Surface` lives there), so with no window yet the
/// answer is `false` and the caller keeps the Java painter.
pub fn set_enabled(on: bool) -> bool {
    if !on {
        clear_hud();
        WANTED.store(false, Ordering::SeqCst);
    }
    #[cfg(target_os = "android")]
    {
        renderer::set_enabled(on)
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = on;
        next_set_token();
        ACTIVE.store(false, Ordering::SeqCst);
        false
    }
}

/// Whether frames go to Vulkan right now. The UI thread asks before it
/// takes a frame for the Java painter.
pub fn active() -> bool {
    ACTIVE.load(Ordering::SeqCst)
}

/// Whether the renderer draws the frames, or will once it has a window.
pub fn wanted() -> bool {
    WANTED.load(Ordering::SeqCst)
}

/// The calls of the UI thread that a frame with meshes waits for its window:
/// a second or two, by the refresh rate.
const MOST_HELD: u32 = 120;

/// Those of the frame that waits now.
static HELD: AtomicU32 = AtomicU32::new(0);

fn holds(wanted: bool, has_scene: bool, held: u32) -> bool {
    wanted && has_scene && held < MOST_HELD
}

/// Whether the UI thread leaves the next frame for the renderer, which has no
/// window yet: only it draws meshes. A window that never comes turns Vulkan
/// off, so that the program goes on.
pub(crate) fn hold(has_scene: bool) -> bool {
    let held = HELD.swap(0, Ordering::SeqCst);
    let holds = holds(wanted(), has_scene, held);
    if holds {
        HELD.store(held + 1, Ordering::SeqCst);
    } else if wanted() && has_scene {
        set_enabled(false);
    }
    holds
}

/// The current run number, for tests.
#[cfg(test)]
fn current_session() -> u64 {
    SESSION.load(Ordering::SeqCst)
}

#[cfg(target_os = "android")]
pub(crate) use renderer::NativeWindow;

/// A surface window arrived in pixels; ownership moves to the renderer.
/// `false` means it was never queued (the handle is then released at
/// once, unused).
#[cfg(target_os = "android")]
pub(crate) fn gpu_window(
    window: NativeWindow,
    width: u32,
    height: u32,
    surface: &'static crate::surface::Surface,
) -> bool {
    renderer::set_window(window, width, height, surface)
}

/// The surface window changed size in pixels. Never blocks the caller;
/// the renderer coalesces a burst to the latest size.
#[cfg(target_os = "android")]
pub(crate) fn gpu_resize(width: u32, height: u32) {
    renderer::resize(width, height);
}

/// The surface window went away. Waits a bounded time for the ack; the
/// window stays the renderer's either way and is released there after
/// teardown, never here on a timeout.
#[cfg(target_os = "android")]
pub(crate) fn gpu_gone() {
    clear_hud();
    renderer::gone();
}

/// A new run in this process starts with the Java painter. Called from
/// `Native.begin` before the surface begins its new run, so no frame
/// of the new run can be taken by the old renderer. The old renderer
/// exits and releases its window; the next run presents only when a
/// fresh `Gpu` surface is handed over again (a new activity does).
pub(crate) fn reset() {
    let session = SESSION.fetch_add(1, Ordering::SeqCst) + 1;
    ACTIVE.store(false, Ordering::SeqCst);
    WANTED.store(false, Ordering::SeqCst);
    reset_hud(session);
}

/// Whether the render thread is alive to take frames.
pub(crate) fn alive() -> bool {
    #[cfg(target_os = "android")]
    {
        renderer::RUNNING.load(Ordering::Relaxed)
    }
    #[cfg(not(target_os = "android"))]
    {
        false
    }
}

#[cfg(target_os = "android")]
#[allow(unsafe_code)]
mod renderer {
    mod scene;

    use super::{
        ACTIVE, Batch, DrawOutcome, SESSION, Vertex, WANTED, classify_acquire, classify_present,
        clear_hud, set_hud,
    };
    use crate::gpu::{MAX_TEXTURES, MAX_VERTICES, TextureCache, TextureKey, ThrashGuard, Turn};
    use crate::image::Image;
    use crate::scene::Drawn;
    use crate::surface::Surface;
    use std::collections::BTreeMap;
    use std::ffi::c_void;
    use std::sync::Mutex;
    use std::sync::atomic::Ordering;
    use std::sync::mpsc::Receiver;
    use std::time::Duration;

    type Handle = *mut c_void;
    type Result = i32;
    const OK: Result = 0;
    const FIFO: i32 = 2;
    // VkShaderStageFlagBits (pinned NDK vulkan_core.h): the fragment
    // bit is 0x10; 0x2 is tessellation control, not fragment.
    const STAGE_VERTEX: i32 = 0x1;
    const STAGE_FRAGMENT: i32 = 0x10;
    const NULL: *mut c_void = std::ptr::null_mut();
    // VkFormat.
    const FLOATS_2: i32 = 103;
    const FLOATS_4: i32 = 109;

    /// pCode must be 4-byte aligned; a plain &[u8] is not.
    #[repr(align(4))]
    struct Spv<const N: usize>([u8; N]);

    /// An owned `ANativeWindow`, released only by the renderer that holds
    /// it, after its swapchain is destroyed. Dropping a queued command
    /// drops the handle with it, so a window is released exactly once and
    /// never by a caller that merely timed out waiting.
    #[cfg(target_os = "android")]
    pub(crate) struct NativeWindow(pub(crate) *mut std::ffi::c_void);

    #[cfg(target_os = "android")]
    impl Drop for NativeWindow {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: this handle came from ANativeWindow_fromSurface and
                // is dropped once, here, on the thread that owns it.
                unsafe {
                    #[link(name = "android")]
                    unsafe extern "C" {
                        fn ANativeWindow_release(window: *mut std::ffi::c_void);
                    }
                    ANativeWindow_release(self.0);
                }
                self.0 = std::ptr::null_mut();
            }
        }
    }

    // SAFETY: ownership of the window moves exactly once, through the
    // command channel, to the renderer thread that releases it;
    // ANativeWindow itself is a thread-safe reference.
    unsafe impl Send for NativeWindow {}

    #[repr(C)]
    struct ApplicationInfo {
        s_type: i32,
        next: *const c_void,
        name: *const i8,
        version: u32,
        engine_name: *const i8,
        engine_version: u32,
        api_version: u32,
    }

    #[repr(C)]
    struct InstanceCreateInfo {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        application_info: *const ApplicationInfo,
        enabled_layer_count: u32,
        layers: *const *const i8,
        enabled_extension_count: u32,
        extensions: *const *const i8,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Extent2d {
        width: u32,
        height: u32,
    }

    #[repr(C)]
    struct SurfaceCapabilities {
        min_image_count: u32,
        max_image_count: u32,
        current_extent: Extent2d,
        min_image_extent: Extent2d,
        max_image_extent: Extent2d,
        max_image_array_layers: u32,
        supported_transforms: u32,
        current_transform: u32,
        supported_composite_alpha: u32,
        supported_usage_flags: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct SurfaceFormat {
        format: i32,
        color_space: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct QueueFamily {
        flags: u32,
        queue_count: u32,
        timestamp_bits: u32,
        granularity: [u32; 3],
    }

    #[repr(C)]
    struct AndroidSurfaceCreateInfo {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        window: *mut c_void,
    }

    #[repr(C)]
    struct DeviceQueueCreateInfo {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        queue_family_index: u32,
        queue_count: u32,
        priorities: *const f32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct DeviceCreateInfo {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        queue_create_info_count: u32,
        queue_create_infos: *const DeviceQueueCreateInfo,
        enabled_layer_count: u32,
        layers: *const *const i8,
        enabled_extension_count: u32,
        extensions: *const *const i8,
        enabled_features: *const c_void,
    }

    #[repr(C)]
    struct SwapchainCreateInfo {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        surface: Handle,
        min_image_count: u32,
        image_format: i32,
        image_color_space: i32,
        image_extent: Extent2d,
        image_array_layers: u32,
        image_usage: u32,
        sharing_mode: i32,
        queue_family_index_count: u32,
        queue_family_indices: *const u32,
        pre_transform: u32,
        composite_alpha: u32,
        present_mode: i32,
        clipped: u32,
        old_swapchain: Handle,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct ImageViewCreateInfo {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        image: Handle,
        view_type: i32,
        format: i32,
        components: [i32; 4],
        subresource_range: [u32; 5],
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct AttachmentDescription {
        flags: u32,
        format: i32,
        samples: i32,
        load_op: i32,
        store_op: i32,
        stencil_load_op: i32,
        stencil_store_op: i32,
        initial_layout: i32,
        final_layout: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct AttachmentReference {
        attachment: u32,
        layout: i32,
    }

    #[repr(C)]
    struct SubpassDescription {
        flags: u32,
        bind_point: i32,
        input_count: u32,
        inputs: *const AttachmentReference,
        color_count: u32,
        colors: *const AttachmentReference,
        resolves: *const AttachmentReference,
        depth_stencil: *const AttachmentReference,
        preserve_count: u32,
        preserves: *const u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct SubpassDependency {
        src_subpass: u32,
        dst_subpass: u32,
        src_stage_mask: u32,
        dst_stage_mask: u32,
        src_access_mask: u32,
        dst_access_mask: u32,
        dependency_flags: u32,
    }

    #[repr(C)]
    struct RenderPassCreateInfo {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        attachment_count: u32,
        attachments: *const AttachmentDescription,
        subpass_count: u32,
        subpasses: *const SubpassDescription,
        dependency_count: u32,
        dependencies: *const SubpassDependency,
    }

    #[repr(C)]
    struct FramebufferCreateInfo {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        render_pass: Handle,
        attachment_count: u32,
        attachments: *const Handle,
        width: u32,
        height: u32,
        layers: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct ShaderStageCreateInfo {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        stage: i32,
        module: Handle,
        name: *const i8,
        specialization: *const c_void,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct VertexBinding {
        binding: u32,
        stride: u32,
        input_rate: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct VertexAttribute {
        location: u32,
        binding: u32,
        format: i32,
        offset: u32,
    }

    #[repr(C)]
    struct PipelineShaderStageState {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        stage_count: u32,
        stages: *const ShaderStageCreateInfo,
        vertex_input: *const VertexInputState,
        input_assembly: *const InputAssemblyState,
        tessellation: *const c_void,
        viewport: *const ViewportState,
        rasterization: *const RasterizationState,
        multisample: *const MultisampleState,
        depth_stencil: *const scene::DepthState,
        color_blend: *const ColorBlendState,
        dynamic: *const DynamicState,
        layout: Handle,
        render_pass: Handle,
        subpass: u32,
        base_pipeline_handle: Handle,
        base_pipeline_index: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CommandBufferBeginInfo {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        inheritance: *const c_void,
    }

    #[repr(C)]
    struct VertexInputState {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        binding_count: u32,
        bindings: *const VertexBinding,
        attribute_count: u32,
        attributes: *const VertexAttribute,
    }

    #[repr(C)]
    struct InputAssemblyState {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        topology: i32,
        primitive_restart: u32,
    }

    #[repr(C)]
    struct ViewportState {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        viewport_count: u32,
        viewports: *const c_void,
        scissor_count: u32,
        scissors: *const c_void,
    }

    #[repr(C)]
    struct RasterizationState {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        depth_clamp: u32,
        discard: u32,
        polygon_mode: i32,
        cull_mode: u32,
        front_face: i32,
        depth_bias_enable: u32,
        depth_bias_constant: f32,
        depth_bias_clamp: f32,
        depth_bias_slope: f32,
        line_width: f32,
    }

    #[repr(C)]
    struct MultisampleState {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        samples: i32,
        sample_shading: u32,
        min_sample_shading: f32,
        sample_mask: *const c_void,
        alpha_to_coverage: u32,
        alpha_to_one: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct ColorBlendAttachment {
        blend_enable: u32,
        src_color_blend: i32,
        dst_color_blend: i32,
        color_blend_op: i32,
        src_alpha_blend: i32,
        dst_alpha_blend: i32,
        alpha_blend_op: i32,
        color_write_mask: u32,
    }

    #[repr(C)]
    struct ColorBlendState {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        logic_op_enable: u32,
        logic_op: i32,
        attachment_count: u32,
        attachments: *const ColorBlendAttachment,
        blend_constants: [f32; 4],
    }

    #[repr(C)]
    struct DynamicState {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        dynamic_count: u32,
        dynamics: *const i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct PipelineLayoutCreateInfo {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        set_layout_count: u32,
        set_layouts: *const Handle,
        push_constant_count: u32,
        push_constants: *const PushConstantRange,
    }

    #[repr(C)]
    struct PushConstantRange {
        stage_flags: u32,
        offset: u32,
        size: u32,
    }

    #[repr(C)]
    struct BufferCreateInfo {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        size: u64,
        usage: u32,
        sharing_mode: i32,
        queue_family_index_count: u32,
        queue_family_indices: *const u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct MemoryRequirements {
        size: u64,
        alignment: u64,
        memory_type_bits: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct FormatProperties {
        linear_tiling_features: u32,
        optimal_tiling_features: u32,
        buffer_features: u32,
    }

    #[repr(C)]
    struct MemoryAllocateInfo {
        s_type: i32,
        next: *const c_void,
        allocation_size: u64,
        memory_type_index: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct MemoryType {
        property_flags: u32,
        heap_index: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct MemoryHeap {
        size: u64,
        flags: u32,
    }

    #[repr(C)]
    struct MemoryProperties {
        type_count: u32,
        types: [MemoryType; 32],
        heap_count: u32,
        heaps: [MemoryHeap; 16],
    }

    #[repr(C)]
    struct CommandPoolCreateInfo {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        queue_family_index: u32,
    }

    #[repr(C)]
    struct CommandBufferAllocateInfo {
        s_type: i32,
        next: *const c_void,
        command_pool: Handle,
        level: i32,
        count: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct RenderPassBeginInfo {
        s_type: i32,
        next: *const c_void,
        render_pass: Handle,
        framebuffer: Handle,
        render_area_offset: [i32; 2],
        render_area_extent: Extent2d,
        clear_value_count: u32,
        clear_values: *const ClearValue,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct ClearValue {
        color: [f32; 4],
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Viewport {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        min_depth: f32,
        max_depth: f32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Rect2d {
        offset: [i32; 2],
        extent: Extent2d,
    }

    #[repr(C)]
    struct SubmitInfo {
        s_type: i32,
        next: *const c_void,
        wait_count: u32,
        waits: *const Handle,
        wait_stages: *const u32,
        command_count: u32,
        commands: *const Handle,
        signal_count: u32,
        signals: *const Handle,
    }

    #[repr(C)]
    struct PresentInfo {
        s_type: i32,
        next: *const c_void,
        wait_count: u32,
        waits: *const Handle,
        swapchain_count: u32,
        swapchains: *const Handle,
        images: *const u32,
        results: *mut Result,
    }

    #[repr(C)]
    struct SemaphoreCreateInfo {
        s_type: i32,
        next: *const c_void,
        flags: u32,
    }

    #[repr(C)]
    struct FenceCreateInfo {
        s_type: i32,
        next: *const c_void,
        flags: u32,
    }

    #[repr(C)]
    struct Extent3d {
        width: u32,
        height: u32,
        depth: u32,
    }

    #[repr(C)]
    struct Offset3d {
        x: i32,
        y: i32,
        z: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct SubresourceRange {
        aspect_mask: u32,
        base_mip_level: u32,
        level_count: u32,
        base_array_layer: u32,
        layer_count: u32,
    }

    #[repr(C)]
    struct SubresourceLayers {
        aspect_mask: u32,
        mip_level: u32,
        base_array_layer: u32,
        layer_count: u32,
    }

    #[repr(C)]
    struct ImageCreateInfo {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        image_type: i32,
        format: i32,
        extent: Extent3d,
        mip_levels: u32,
        array_layers: u32,
        samples: i32,
        tiling: i32,
        usage: u32,
        sharing_mode: i32,
        queue_family_index_count: u32,
        queue_family_indices: *const u32,
        initial_layout: i32,
    }

    #[repr(C)]
    struct ImageMemoryBarrier {
        s_type: i32,
        next: *const c_void,
        src_access_mask: u32,
        dst_access_mask: u32,
        old_layout: i32,
        new_layout: i32,
        src_queue_family_index: u32,
        dst_queue_family_index: u32,
        image: Handle,
        subresource_range: SubresourceRange,
    }

    #[repr(C)]
    struct BufferImageCopy {
        buffer_offset: u64,
        buffer_row_length: u32,
        buffer_image_height: u32,
        image_subresource: SubresourceLayers,
        image_offset: Offset3d,
        image_extent: Extent3d,
    }

    #[repr(C)]
    struct DescriptorSetLayoutBinding {
        binding: u32,
        descriptor_type: i32,
        descriptor_count: u32,
        stage_flags: u32,
        immutable_samplers: *const c_void,
    }

    #[repr(C)]
    struct DescriptorSetLayoutCreateInfo {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        binding_count: u32,
        bindings: *const DescriptorSetLayoutBinding,
    }

    #[repr(C)]
    struct DescriptorPoolSize {
        descriptor_type: i32,
        descriptor_count: u32,
    }

    #[repr(C)]
    struct DescriptorPoolCreateInfo {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        max_sets: u32,
        pool_size_count: u32,
        pool_sizes: *const DescriptorPoolSize,
    }

    #[repr(C)]
    struct DescriptorSetAllocateInfo {
        s_type: i32,
        next: *const c_void,
        descriptor_pool: Handle,
        descriptor_set_count: u32,
        set_layouts: *const Handle,
    }

    #[repr(C)]
    struct DescriptorImageInfo {
        sampler: Handle,
        image_view: Handle,
        image_layout: i32,
    }

    #[repr(C)]
    struct WriteDescriptorSet {
        s_type: i32,
        next: *const c_void,
        dst_set: Handle,
        dst_binding: u32,
        dst_array_element: u32,
        descriptor_count: u32,
        descriptor_type: i32,
        image_info: *const DescriptorImageInfo,
        buffer_info: *const c_void,
        texel_buffer_view: *const c_void,
    }

    #[repr(C)]
    struct SamplerCreateInfo {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        mag_filter: i32,
        min_filter: i32,
        mipmap_mode: i32,
        address_mode_u: i32,
        address_mode_v: i32,
        address_mode_w: i32,
        mip_lod_bias: f32,
        anisotropy_enable: u32,
        max_anisotropy: f32,
        compare_enable: u32,
        compare_op: i32,
        min_lod: f32,
        max_lod: f32,
        border_color: i32,
        unnormalized_coordinates: u32,
    }

    #[link(name = "vulkan")]
    unsafe extern "C" {
        fn vkCreateInstance(
            info: *const InstanceCreateInfo,
            alloc: *const c_void,
            instance: *mut Handle,
        ) -> Result;
        fn vkDestroyInstance(instance: Handle, alloc: *const c_void);
        fn vkEnumeratePhysicalDevices(
            instance: Handle,
            count: *mut u32,
            devices: *mut Handle,
        ) -> Result;
        fn vkGetPhysicalDeviceQueueFamilyProperties(
            device: Handle,
            count: *mut u32,
            properties: *mut QueueFamily,
        );
        fn vkGetPhysicalDeviceMemoryProperties(device: Handle, properties: *mut MemoryProperties);
        fn vkGetPhysicalDeviceFormatProperties(
            device: Handle,
            format: i32,
            properties: *mut FormatProperties,
        );
        fn vkCreateDevice(
            device: Handle,
            info: *const DeviceCreateInfo,
            alloc: *const c_void,
            created: *mut Handle,
        ) -> Result;
        fn vkDestroyDevice(device: Handle, alloc: *const c_void);
        fn vkGetDeviceQueue(device: Handle, family: u32, index: u32, queue: *mut Handle);
        fn vkGetDeviceProcAddr(device: Handle, name: *const i8) -> *const c_void;
        fn vkGetInstanceProcAddr(instance: Handle, name: *const i8) -> *const c_void;
        fn vkCreateImageView(
            device: Handle,
            info: *const ImageViewCreateInfo,
            alloc: *const c_void,
            view: *mut Handle,
        ) -> Result;
        fn vkDestroyImageView(device: Handle, view: Handle, alloc: *const c_void);
        fn vkCreateRenderPass(
            device: Handle,
            info: *const RenderPassCreateInfo,
            alloc: *const c_void,
            pass: *mut Handle,
        ) -> Result;
        fn vkDestroyRenderPass(device: Handle, pass: Handle, alloc: *const c_void);
        fn vkCreateFramebuffer(
            device: Handle,
            info: *const FramebufferCreateInfo,
            alloc: *const c_void,
            framebuffer: *mut Handle,
        ) -> Result;
        fn vkDestroyFramebuffer(device: Handle, framebuffer: Handle, alloc: *const c_void);
        fn vkCreateShaderModule(
            device: Handle,
            info: *const c_void,
            alloc: *const c_void,
            module: *mut Handle,
        ) -> Result;
        fn vkDestroyShaderModule(device: Handle, module: Handle, alloc: *const c_void);
        fn vkCreatePipelineLayout(
            device: Handle,
            info: *const PipelineLayoutCreateInfo,
            alloc: *const c_void,
            layout: *mut Handle,
        ) -> Result;
        fn vkDestroyPipelineLayout(device: Handle, layout: Handle, alloc: *const c_void);
        fn vkCreateGraphicsPipelines(
            device: Handle,
            cache: Handle,
            count: u32,
            infos: *const PipelineShaderStageState,
            alloc: *const c_void,
            pipelines: *mut Handle,
        ) -> Result;
        fn vkDestroyPipeline(device: Handle, pipeline: Handle, alloc: *const c_void);
        fn vkCreateBuffer(
            device: Handle,
            info: *const BufferCreateInfo,
            alloc: *const c_void,
            buffer: *mut Handle,
        ) -> Result;
        fn vkDestroyBuffer(device: Handle, buffer: Handle, alloc: *const c_void);
        fn vkGetBufferMemoryRequirements(
            device: Handle,
            buffer: Handle,
            req: *mut MemoryRequirements,
        );
        fn vkAllocateMemory(
            device: Handle,
            info: *const MemoryAllocateInfo,
            alloc: *const c_void,
            memory: *mut Handle,
        ) -> Result;
        fn vkFreeMemory(device: Handle, memory: Handle, alloc: *const c_void);
        fn vkBindBufferMemory(
            device: Handle,
            buffer: Handle,
            memory: Handle,
            offset: u64,
        ) -> Result;
        fn vkMapMemory(
            device: Handle,
            memory: Handle,
            offset: u64,
            size: u64,
            flags: u32,
            data: *mut *mut c_void,
        ) -> Result;
        fn vkUnmapMemory(device: Handle, memory: Handle);
        fn vkCreateCommandPool(
            device: Handle,
            info: *const CommandPoolCreateInfo,
            alloc: *const c_void,
            pool: *mut Handle,
        ) -> Result;
        fn vkDestroyCommandPool(device: Handle, pool: Handle, alloc: *const c_void);
        fn vkAllocateCommandBuffers(
            device: Handle,
            info: *const CommandBufferAllocateInfo,
            buffers: *mut Handle,
        ) -> Result;
        fn vkResetCommandBuffer(buffer: Handle, flags: u32) -> Result;
        fn vkBeginCommandBuffer(buffer: Handle, info: *const CommandBufferBeginInfo) -> Result;
        fn vkEndCommandBuffer(buffer: Handle) -> Result;
        fn vkCmdSetViewport(buffer: Handle, first: u32, count: u32, viewports: *const Viewport);
        fn vkCmdSetScissor(buffer: Handle, first: u32, count: u32, scissors: *const Rect2d);
        fn vkCmdBindPipeline(buffer: Handle, bind_point: i32, pipeline: Handle);
        fn vkCmdBindVertexBuffers(
            buffer: Handle,
            first: u32,
            count: u32,
            buffers: *const Handle,
            offsets: *const u64,
        );
        fn vkCmdBeginRenderPass(buffer: Handle, info: *const RenderPassBeginInfo, contents: i32);
        fn vkCmdEndRenderPass(buffer: Handle);
        fn vkCmdDraw(
            buffer: Handle,
            vertex_count: u32,
            instance_count: u32,
            first_vertex: u32,
            first_instance: u32,
        );
        fn vkQueueSubmit(
            queue: Handle,
            count: u32,
            submits: *const SubmitInfo,
            fence: Handle,
        ) -> Result;
        fn vkDeviceWaitIdle(device: Handle) -> Result;
        fn vkCreateSemaphore(
            device: Handle,
            info: *const SemaphoreCreateInfo,
            alloc: *const c_void,
            semaphore: *mut Handle,
        ) -> Result;
        fn vkDestroySemaphore(device: Handle, semaphore: Handle, alloc: *const c_void);
        fn vkCreateFence(
            device: Handle,
            info: *const FenceCreateInfo,
            alloc: *const c_void,
            fence: *mut Handle,
        ) -> Result;
        fn vkDestroyFence(device: Handle, fence: Handle, alloc: *const c_void);
        fn vkWaitForFences(
            device: Handle,
            count: u32,
            fences: *const Handle,
            wait_all: u32,
            timeout: u64,
        ) -> Result;
        fn vkResetFences(device: Handle, count: u32, fences: *const Handle) -> Result;
        fn vkCreateImage(
            device: Handle,
            info: *const ImageCreateInfo,
            alloc: *const c_void,
            image: *mut Handle,
        ) -> Result;
        fn vkDestroyImage(device: Handle, image: Handle, alloc: *const c_void);
        fn vkGetImageMemoryRequirements(
            device: Handle,
            image: Handle,
            requirements: *mut MemoryRequirements,
        );
        fn vkBindImageMemory(device: Handle, image: Handle, memory: Handle, offset: u64) -> Result;
        fn vkCreateSampler(
            device: Handle,
            info: *const SamplerCreateInfo,
            alloc: *const c_void,
            sampler: *mut Handle,
        ) -> Result;
        fn vkDestroySampler(device: Handle, sampler: Handle, alloc: *const c_void);
        fn vkCreateDescriptorSetLayout(
            device: Handle,
            info: *const DescriptorSetLayoutCreateInfo,
            alloc: *const c_void,
            layout: *mut Handle,
        ) -> Result;
        fn vkDestroyDescriptorSetLayout(device: Handle, layout: Handle, alloc: *const c_void);
        fn vkCreateDescriptorPool(
            device: Handle,
            info: *const DescriptorPoolCreateInfo,
            alloc: *const c_void,
            pool: *mut Handle,
        ) -> Result;
        fn vkDestroyDescriptorPool(device: Handle, pool: Handle, alloc: *const c_void);
        fn vkAllocateDescriptorSets(
            device: Handle,
            info: *const DescriptorSetAllocateInfo,
            sets: *mut Handle,
        ) -> Result;
        fn vkFreeDescriptorSets(
            device: Handle,
            pool: Handle,
            count: u32,
            sets: *const Handle,
        ) -> Result;
        fn vkUpdateDescriptorSets(
            device: Handle,
            write_count: u32,
            writes: *const WriteDescriptorSet,
            copy_count: u32,
            copies: *const c_void,
        );
        fn vkCmdCopyBufferToImage(
            buffer: Handle,
            src: Handle,
            dst: Handle,
            layout: i32,
            region_count: u32,
            regions: *const BufferImageCopy,
        );
        fn vkCmdPipelineBarrier(
            buffer: Handle,
            src_stage: u32,
            dst_stage: u32,
            dependency_flags: u32,
            memory_barrier_count: u32,
            memory_barriers: *const c_void,
            buffer_barrier_count: u32,
            buffer_barriers: *const c_void,
            image_barrier_count: u32,
            image_barriers: *const ImageMemoryBarrier,
        );
        fn vkCmdBindDescriptorSets(
            buffer: Handle,
            bind_point: i32,
            layout: Handle,
            first_set: u32,
            set_count: u32,
            sets: *const Handle,
            dynamic_count: u32,
            dynamics: *const u32,
        );
    }

    type CreateAndroidSurface = unsafe extern "C" fn(
        instance: Handle,
        info: *const AndroidSurfaceCreateInfo,
        alloc: *const c_void,
        surface: *mut Handle,
    ) -> Result;
    type SurfaceSupport = unsafe extern "C" fn(
        device: Handle,
        family: u32,
        surface: Handle,
        supported: *mut u32,
    ) -> Result;
    type SurfaceCapsFn = unsafe extern "C" fn(
        device: Handle,
        surface: Handle,
        capabilities: *mut SurfaceCapabilities,
    ) -> Result;
    type SurfaceFormats = unsafe extern "C" fn(
        device: Handle,
        surface: Handle,
        count: *mut u32,
        formats: *mut SurfaceFormat,
    ) -> Result;
    type SurfacePresentModes = unsafe extern "C" fn(
        device: Handle,
        surface: Handle,
        count: *mut u32,
        modes: *mut i32,
    ) -> Result;
    type CreateSwapchain = unsafe extern "C" fn(
        device: Handle,
        info: *const SwapchainCreateInfo,
        alloc: *const c_void,
        swapchain: *mut Handle,
    ) -> Result;
    type GetSwapchainImages = unsafe extern "C" fn(
        device: Handle,
        swapchain: Handle,
        count: *mut u32,
        images: *mut Handle,
    ) -> Result;
    type AcquireNextImage = unsafe extern "C" fn(
        device: Handle,
        swapchain: Handle,
        timeout: u64,
        semaphore: Handle,
        fence: Handle,
        image: *mut u32,
    ) -> Result;
    type QueuePresent = unsafe extern "C" fn(queue: Handle, info: *const PresentInfo) -> Result;

    struct Extensions {
        create_surface: CreateAndroidSurface,
        surface_support: SurfaceSupport,
        surface_capabilities: SurfaceCapsFn,
        surface_formats: SurfaceFormats,
        surface_present_modes: SurfacePresentModes,
        create_swapchain: CreateSwapchain,
        destroy_swapchain: unsafe extern "C" fn(Handle, Handle, *const c_void),
        get_swapchain_images: GetSwapchainImages,
        acquire_next_image: AcquireNextImage,
        queue_present: QueuePresent,
        destroy_surface: unsafe extern "C" fn(Handle, Handle, *const c_void),
    }

    fn proc<T: Sized>(table: *mut c_void, name: &[u8]) -> Option<T> {
        // SAFETY: the caller names a Vulkan entry point; a missing one is
        // a failed probe, never a call through null. Function pointers and
        // `*const c_void` have the same size.
        unsafe {
            let found = if table.is_null() {
                std::ptr::null()
            } else {
                vkGetDeviceProcAddr(table, name.as_ptr().cast::<i8>())
            };
            if found.is_null() {
                None
            } else {
                // SAFETY: every `T` here is a Vulkan function pointer type
                // (one pointer wide), as the callers pass.
                Some(std::mem::transmute_copy::<*const c_void, T>(&found))
            }
        }
    }

    // Layouts transcribed from the pinned NDK vulkan_core.h.
    const _: () = {
        assert!(std::mem::size_of::<CommandBufferBeginInfo>() == 32);
        assert!(std::mem::offset_of!(CommandBufferBeginInfo, inheritance) == 24);
        assert!(std::mem::size_of::<MemoryProperties>() == 520);
        assert!(std::mem::offset_of!(MemoryProperties, heaps) == 264);
        assert!(std::mem::size_of::<QueueFamily>() == 24);
        assert!(std::mem::offset_of!(QueueFamily, granularity) == 12);
        assert!(std::mem::size_of::<ImageCreateInfo>() == 88);
        assert!(std::mem::offset_of!(ImageCreateInfo, extent) == 28);
        assert!(std::mem::offset_of!(ImageCreateInfo, initial_layout) == 80);
        assert!(std::mem::size_of::<ImageMemoryBarrier>() == 72);
        assert!(std::mem::offset_of!(ImageMemoryBarrier, image) == 40);
        assert!(std::mem::size_of::<BufferImageCopy>() == 56);
        assert!(std::mem::offset_of!(BufferImageCopy, image_offset) == 32);
        assert!(std::mem::size_of::<SamplerCreateInfo>() == 80);
        assert!(std::mem::size_of::<DescriptorSetLayoutCreateInfo>() == 32);
        assert!(std::mem::size_of::<DescriptorPoolCreateInfo>() == 40);
        assert!(std::mem::size_of::<DescriptorSetAllocateInfo>() == 40);
        assert!(std::mem::size_of::<WriteDescriptorSet>() == 64);
        assert!(std::mem::offset_of!(WriteDescriptorSet, image_info) == 40);
        assert!(std::mem::size_of::<DescriptorImageInfo>() == 24);
        assert!(std::mem::size_of::<SubresourceRange>() == 20);
        assert!(std::mem::size_of::<FormatProperties>() == 12);
    };

    fn instance_proc<T: Sized>(instance: Handle, name: &[u8]) -> Option<T> {
        // SAFETY: as `proc`, at the instance level. Surface creation and
        // the physical-device surface queries are instance functions.
        unsafe {
            let found = vkGetInstanceProcAddr(instance, name.as_ptr().cast::<i8>());
            if found.is_null() {
                None
            } else {
                // SAFETY: every `T` here is a Vulkan function pointer type
                // (one pointer wide), as the callers pass.
                Some(std::mem::transmute_copy::<*const c_void, T>(&found))
            }
        }
    }

    struct Swapchain {
        handle: Handle,
        surface: Handle,
        extent: Extent2d,
        turn: Turn,
        /// (image view, framebuffer) per swapchain image.
        views: Vec<(Handle, Handle)>,
        /// One present semaphore per image, with the swapchain.
        rendered: Vec<Handle>,
        render_pass: Handle,
        pipeline: Handle,
        layout: Handle,
        format: i32,
        /// What draws meshes into these images, from the first frame with one.
        scene: Option<scene::Target>,
    }

    /// What a pipeline has of its own; the rest is the same for all.
    struct PipelineSpec<'a> {
        name: &'a str,
        vertex: &'a [u8],
        fragment: &'a [u8],
        bindings: &'a [VertexBinding],
        attributes: &'a [VertexAttribute],
        cull_mode: u32,
        /// For a pass with a depth buffer.
        depth: Option<&'a scene::DepthState>,
        sets: &'a [Handle],
        /// Read by the vertex shader.
        push_constant_bytes: u32,
    }

    /// One uploaded texture: its image, memory, view and the
    /// descriptor set that samples it. Lives in the cache until
    /// `gpu::TextureCache` names it for eviction.
    struct TextureEntry {
        key: TextureKey,
        image: Handle,
        memory: Handle,
        view: Handle,
        set: Handle,
    }

    struct Renderer {
        instance: Handle,
        device: Handle,
        physical: Handle,
        family: u32,
        queue: Handle,
        extensions: Extensions,
        window: Option<NativeWindow>,
        extent: Extent2d,
        wanted: bool,
        announced: bool,
        swapchain: Option<Box<Swapchain>>,
        pool: Handle,
        commands: Handle,
        vertex_buffer: Handle,
        vertex_memory: Handle,
        vertex_mapped: *mut c_void,
        image_ready: Handle,
        fence: Handle,
        upload_commands: Handle,
        desc_layout: Handle,
        desc_pool: Handle,
        sampler: Handle,
        textures: Vec<TextureEntry>,
        cache: TextureCache,
        thrash: ThrashGuard,
        white: Option<Box<TextureEntry>>,
        scene: scene::Buffers,
    }

    impl Renderer {
        fn new() -> Option<Self> {
            // SAFETY: every call below is checked; a failed step drops
            // what was made and the probe answers `false`.
            unsafe {
                let app = ApplicationInfo {
                    s_type: 0,
                    next: std::ptr::null(),
                    name: c"agentica-canvas".as_ptr().cast::<i8>(),
                    version: 0x00400000,
                    engine_name: c"agentica-micro".as_ptr().cast::<i8>(),
                    engine_version: 0x00400000,
                    api_version: (1 << 22),
                };
                let ext_names = [
                    c"VK_KHR_surface".as_ptr().cast::<i8>(),
                    c"VK_KHR_android_surface".as_ptr().cast::<i8>(),
                ];
                let info = InstanceCreateInfo {
                    s_type: 1,
                    next: std::ptr::null(),
                    flags: 0,
                    application_info: &app,
                    enabled_layer_count: 0,
                    layers: std::ptr::null(),
                    enabled_extension_count: ext_names.len() as u32,
                    extensions: ext_names.as_ptr(),
                };
                let mut instance: Handle = NULL;
                if vkCreateInstance(&info, std::ptr::null(), &mut instance) != OK
                    || instance.is_null()
                {
                    return None;
                }
                let mut found = match Renderer::probe(instance) {
                    Some(found) => found,
                    None => {
                        vkDestroyInstance(instance, std::ptr::null());
                        return None;
                    }
                };
                found.instance = instance;
                Some(found)
            }
        }

        // SAFETY: `instance` is live; on `None` the caller keeps owning it.
        unsafe fn probe(instance: Handle) -> Option<Self> {
            // SAFETY: the probe only reads what the loader enumerates.
            unsafe {
                let ext_device = c"VK_KHR_swapchain";
                let mut count = 0u32;
                if vkEnumeratePhysicalDevices(instance, &mut count, std::ptr::null_mut()) != OK
                    || count == 0
                {
                    return None;
                }
                let mut devices = vec![NULL; count as usize];
                if vkEnumeratePhysicalDevices(instance, &mut count, devices.as_mut_ptr()) != OK {
                    return None;
                }
                let mut chosen: Option<(Handle, u32)> = None;
                for physical in devices {
                    if physical.is_null() {
                        continue;
                    }
                    let mut families = 0u32;
                    vkGetPhysicalDeviceQueueFamilyProperties(
                        physical,
                        &mut families,
                        std::ptr::null_mut(),
                    );
                    let mut properties = vec![
                        QueueFamily {
                            flags: 0,
                            queue_count: 0,
                            timestamp_bits: 0,
                            granularity: [0; 3],
                        };
                        families.max(1) as usize
                    ];
                    vkGetPhysicalDeviceQueueFamilyProperties(
                        physical,
                        &mut families,
                        properties.as_mut_ptr(),
                    );
                    let Some(family) = properties
                        .iter()
                        .enumerate()
                        .find(|(_, q)| q.flags & 0x1 != 0 && q.queue_count > 0)
                        .map(|(index, _)| index as u32)
                    else {
                        continue;
                    };
                    // Textures are B8G8R8A8_UNORM (44) sampled with
                    // optimal tiling; a device without that feature
                    // cannot run this backend at all. SAMPLED_IMAGE
                    // is 0x1 in VkFormatFeatureFlags (pinned header).
                    let mut format_properties = FormatProperties {
                        linear_tiling_features: 0,
                        optimal_tiling_features: 0,
                        buffer_features: 0,
                    };
                    vkGetPhysicalDeviceFormatProperties(physical, 44, &mut format_properties);
                    if format_properties.optimal_tiling_features & 0x1 == 0 {
                        continue;
                    }
                    // A present-capable family needs a surface; without a
                    // window the graphics family is the probe's answer, and
                    // the window step re-checks present support.
                    chosen = Some((physical, family));
                    break;
                }
                let (physical, family) = chosen?;
                let mut device: Handle = NULL;
                let priority = 1.0f32;
                let queue_info = DeviceQueueCreateInfo {
                    s_type: 2,
                    next: std::ptr::null(),
                    flags: 0,
                    queue_family_index: family,
                    queue_count: 1,
                    priorities: &priority,
                };
                let dev_ext = [ext_device.as_ptr().cast::<i8>()];
                let device_info = DeviceCreateInfo {
                    s_type: 3,
                    next: std::ptr::null(),
                    flags: 0,
                    queue_create_info_count: 1,
                    queue_create_infos: &queue_info,
                    enabled_layer_count: 0,
                    layers: std::ptr::null(),
                    enabled_extension_count: 1,
                    extensions: dev_ext.as_ptr(),
                    enabled_features: std::ptr::null(),
                };
                if vkCreateDevice(physical, &device_info, std::ptr::null(), &mut device) != OK
                    || device.is_null()
                {
                    return None;
                }
                let mut queue: Handle = NULL;
                vkGetDeviceQueue(device, family, 0, &mut queue);
                if queue.is_null() {
                    vkDestroyDevice(device, std::ptr::null());
                    return None;
                }
                // Surface creation and queries come from the instance;
                // swapchain calls come from the device.
                let extensions = match (|| {
                    Some(Extensions {
                        create_surface: instance_proc(instance, b"vkCreateAndroidSurfaceKHR\0")?,
                        surface_support: instance_proc(
                            instance,
                            b"vkGetPhysicalDeviceSurfaceSupportKHR\0",
                        )?,
                        surface_capabilities: instance_proc(
                            instance,
                            b"vkGetPhysicalDeviceSurfaceCapabilitiesKHR\0",
                        )?,
                        surface_formats: instance_proc(
                            instance,
                            b"vkGetPhysicalDeviceSurfaceFormatsKHR\0",
                        )?,
                        surface_present_modes: instance_proc(
                            instance,
                            b"vkGetPhysicalDeviceSurfacePresentModesKHR\0",
                        )?,
                        destroy_surface: instance_proc(instance, b"vkDestroySurfaceKHR\0")?,
                        create_swapchain: proc(device, b"vkCreateSwapchainKHR\0")?,
                        destroy_swapchain: proc(device, b"vkDestroySwapchainKHR\0")?,
                        get_swapchain_images: proc(device, b"vkGetSwapchainImagesKHR\0")?,
                        acquire_next_image: proc(device, b"vkAcquireNextImageKHR\0")?,
                        queue_present: proc(device, b"vkQueuePresentKHR\0")?,
                    })
                })() {
                    Some(extensions) => extensions,
                    None => {
                        vkDestroyDevice(device, std::ptr::null());
                        return None;
                    }
                };
                Some(Self {
                    instance: NULL,
                    device,
                    physical,
                    family,
                    queue,
                    extensions,
                    window: None,
                    extent: Extent2d {
                        width: 0,
                        height: 0,
                    },
                    wanted: false,
                    announced: false,
                    swapchain: None,
                    pool: NULL,
                    commands: NULL,
                    vertex_buffer: NULL,
                    vertex_memory: NULL,
                    vertex_mapped: std::ptr::null_mut(),
                    image_ready: NULL,
                    fence: NULL,
                    upload_commands: NULL,
                    desc_layout: NULL,
                    desc_pool: NULL,
                    sampler: NULL,
                    textures: Vec::new(),
                    cache: TextureCache::new(),
                    thrash: ThrashGuard::new(),
                    white: None,
                    scene: scene::Buffers::default(),
                })
            }
        }

        fn want(&mut self, on: bool) {
            self.wanted = on;
            WANTED.store(on, Ordering::SeqCst);
        }

        fn log(&self, line: &str) {
            crate::jni::log_line(line);
        }

        // SAFETY: called on the render thread, which owns every handle.
        unsafe fn make_swapchain(&mut self) -> bool {
            // SAFETY: the window and device are checked live on this thread.
            unsafe {
                let Some(window) = self.window.as_ref().map(|w| w.0) else {
                    return false;
                };
                if self.extent.width == 0 || self.extent.height == 0 {
                    return false;
                }
                let surface_info = AndroidSurfaceCreateInfo {
                    s_type: 1000008000,
                    next: std::ptr::null(),
                    flags: 0,
                    window,
                };
                let mut surface: Handle = NULL;
                if (self.extensions.create_surface)(
                    self.instance,
                    &surface_info,
                    std::ptr::null(),
                    &mut surface,
                ) != OK
                    || surface.is_null()
                {
                    return false;
                }
                let mut supported = 0u32;
                if (self.extensions.surface_support)(
                    self.physical,
                    self.family,
                    surface,
                    &mut supported,
                ) != OK
                    || supported == 0
                {
                    (self.extensions.destroy_surface)(self.instance, surface, std::ptr::null());
                    return false;
                }
                // SAFETY: a zeroed capabilities struct is fully overwritten.
                let mut caps: SurfaceCapabilities = std::mem::zeroed();
                if (self.extensions.surface_capabilities)(self.physical, surface, &mut caps) != OK {
                    (self.extensions.destroy_surface)(self.instance, surface, std::ptr::null());
                    return false;
                }
                if caps.supported_usage_flags & 0x10 == 0 {
                    // No COLOR_ATTACHMENT usage: nothing to render into.
                    (self.extensions.destroy_surface)(self.instance, surface, std::ptr::null());
                    return false;
                }
                let mut format_count = 0u32;
                if (self.extensions.surface_formats)(
                    self.physical,
                    surface,
                    &mut format_count,
                    std::ptr::null_mut(),
                ) != OK
                    || format_count == 0
                {
                    (self.extensions.destroy_surface)(self.instance, surface, std::ptr::null());
                    return false;
                }
                let mut formats = vec![
                    SurfaceFormat {
                        format: 0,
                        color_space: 0,
                    };
                    format_count as usize
                ];
                if (self.extensions.surface_formats)(
                    self.physical,
                    surface,
                    &mut format_count,
                    formats.as_mut_ptr(),
                ) != OK
                {
                    (self.extensions.destroy_surface)(self.instance, surface, std::ptr::null());
                    return false;
                }
                // UNORM first, with the SRGB_NONLINEAR color space:
                // see `choose_format`. None means the Canvas fallback.
                let pairs: Vec<(i32, i32)> =
                    formats.iter().map(|f| (f.format, f.color_space)).collect();
                let chosen = super::choose_format(&pairs);
                let Some((format, color_space)) = chosen else {
                    (self.extensions.destroy_surface)(self.instance, surface, std::ptr::null());
                    return false;
                };
                // VkCompositeAlphaFlagBitsKHR, first supported wins.
                let composite_alpha = [0x1u32, 0x2, 0x4, 0x8]
                    .into_iter()
                    .find(|flag| caps.supported_composite_alpha & flag != 0)
                    .unwrap_or(0x1);
                let mut modes = 0u32;
                (self.extensions.surface_present_modes)(
                    self.physical,
                    surface,
                    &mut modes,
                    std::ptr::null_mut(),
                );
                let mut present_modes = vec![0i32; modes.max(1) as usize];
                if modes > 0 {
                    (self.extensions.surface_present_modes)(
                        self.physical,
                        surface,
                        &mut modes,
                        present_modes.as_mut_ptr(),
                    );
                }
                if modes == 0 || !present_modes.contains(&FIFO) {
                    // FIFO is mandatory in Vulkan; its absence is a no.
                    (self.extensions.destroy_surface)(self.instance, surface, std::ptr::null());
                    return false;
                }
                let extent = if caps.current_extent.width != u32::MAX
                    && caps.current_extent.height != u32::MAX
                {
                    caps.current_extent
                } else {
                    // Clamped only when the range is sane.
                    let clamped = |value: u32, min: u32, max: u32| {
                        if min <= max {
                            value.clamp(min, max)
                        } else {
                            value
                        }
                    };
                    Extent2d {
                        width: clamped(
                            self.extent.width,
                            caps.min_image_extent.width,
                            caps.max_image_extent.width,
                        ),
                        height: clamped(
                            self.extent.height,
                            caps.min_image_extent.height,
                            caps.max_image_extent.height,
                        ),
                    }
                };
                if extent.width == 0 || extent.height == 0 {
                    (self.extensions.destroy_surface)(self.instance, surface, std::ptr::null());
                    return false;
                }
                let turn = Turn::of(caps.current_transform);
                let [width, height] = turn.image([extent.width, extent.height]);
                let extent = Extent2d { width, height };
                let image_count = caps.min_image_count.saturating_add(1).max(2).min(
                    if caps.max_image_count == 0 {
                        u32::MAX
                    } else {
                        caps.max_image_count
                    },
                );
                let create = SwapchainCreateInfo {
                    s_type: 1000001000,
                    next: std::ptr::null(),
                    flags: 0,
                    surface,
                    min_image_count: image_count,
                    image_format: format,
                    image_color_space: color_space,
                    image_extent: extent,
                    image_array_layers: 1,
                    image_usage: super::USAGE_COLOR_ATTACHMENT,
                    sharing_mode: 0,
                    queue_family_index_count: 0,
                    queue_family_indices: std::ptr::null(),
                    pre_transform: caps.current_transform,
                    composite_alpha,
                    present_mode: FIFO,
                    clipped: 1,
                    old_swapchain: NULL,
                };
                let mut swapchain: Handle = NULL;
                if (self.extensions.create_swapchain)(
                    self.device,
                    &create,
                    std::ptr::null(),
                    &mut swapchain,
                ) != OK
                    || swapchain.is_null()
                {
                    (self.extensions.destroy_surface)(self.instance, surface, std::ptr::null());
                    return false;
                }
                let mut image_count = 0u32;
                (self.extensions.get_swapchain_images)(
                    self.device,
                    swapchain,
                    &mut image_count,
                    std::ptr::null_mut(),
                );
                let mut images = vec![NULL; image_count.max(1) as usize];
                if (self.extensions.get_swapchain_images)(
                    self.device,
                    swapchain,
                    &mut image_count,
                    images.as_mut_ptr(),
                ) != OK
                {
                    (self.extensions.destroy_swapchain)(self.device, swapchain, std::ptr::null());
                    (self.extensions.destroy_surface)(self.instance, surface, std::ptr::null());
                    return false;
                }
                images.truncate(image_count as usize);
                let mut views = Vec::new();
                let torn =
                    |renderer: &Self, views: &mut Vec<(Handle, Handle)>, rest: &mut Vec<Handle>| {
                        // Framebuffers first: they depend on the views.
                        for done in rest.drain(..) {
                            vkDestroyFramebuffer(renderer.device, done, std::ptr::null());
                        }
                        for (view, _) in views.drain(..) {
                            vkDestroyImageView(renderer.device, view, std::ptr::null());
                        }
                    };
                for image in &images {
                    let view_info = ImageViewCreateInfo {
                        s_type: 15,
                        next: std::ptr::null(),
                        flags: 0,
                        image: *image,
                        view_type: 1,
                        format,
                        components: [0, 0, 0, 0],
                        subresource_range: [0x1, 0, 1, 0, 1],
                    };
                    let mut view: Handle = NULL;
                    if vkCreateImageView(self.device, &view_info, std::ptr::null(), &mut view) != OK
                    {
                        torn(self, &mut views, &mut Vec::new());
                        (self.extensions.destroy_swapchain)(
                            self.device,
                            swapchain,
                            std::ptr::null(),
                        );
                        (self.extensions.destroy_surface)(self.instance, surface, std::ptr::null());
                        return false;
                    }
                    views.push((view, NULL));
                }
                let attachment = AttachmentDescription {
                    flags: 0,
                    format,
                    samples: 1,
                    load_op: 1,
                    store_op: 0,
                    stencil_load_op: 2,
                    stencil_store_op: 1,
                    initial_layout: 0,
                    final_layout: 1000001002,
                };
                let reference = AttachmentReference {
                    attachment: 0,
                    layout: 2,
                };
                let subpass = SubpassDescription {
                    flags: 0,
                    bind_point: 0,
                    input_count: 0,
                    inputs: std::ptr::null(),
                    color_count: 1,
                    colors: &reference,
                    resolves: std::ptr::null(),
                    depth_stencil: std::ptr::null(),
                    preserve_count: 0,
                    preserves: std::ptr::null(),
                };
                let dependency = SubpassDependency {
                    src_subpass: u32::MAX,
                    dst_subpass: 0,
                    src_stage_mask: 0x400,
                    dst_stage_mask: 0x400,
                    src_access_mask: 0,
                    dst_access_mask: 0x100,
                    dependency_flags: 0,
                };
                let pass_info = RenderPassCreateInfo {
                    s_type: 38,
                    next: std::ptr::null(),
                    flags: 0,
                    attachment_count: 1,
                    attachments: &attachment,
                    subpass_count: 1,
                    subpasses: &subpass,
                    dependency_count: 1,
                    dependencies: &dependency,
                };
                let mut render_pass: Handle = NULL;
                if vkCreateRenderPass(self.device, &pass_info, std::ptr::null(), &mut render_pass)
                    != OK
                {
                    torn(self, &mut views, &mut Vec::new());
                    (self.extensions.destroy_swapchain)(self.device, swapchain, std::ptr::null());
                    (self.extensions.destroy_surface)(self.instance, surface, std::ptr::null());
                    return false;
                }
                for slot in views.iter_mut() {
                    let fb_info = FramebufferCreateInfo {
                        s_type: 37,
                        next: std::ptr::null(),
                        flags: 0,
                        render_pass,
                        attachment_count: 1,
                        attachments: &slot.0,
                        width: extent.width,
                        height: extent.height,
                        layers: 1,
                    };
                    let mut framebuffer: Handle = NULL;
                    if vkCreateFramebuffer(
                        self.device,
                        &fb_info,
                        std::ptr::null(),
                        &mut framebuffer,
                    ) != OK
                    {
                        // Every framebuffer made so far rides in a
                        // slot's second half; free them all, not none.
                        let mut made: Vec<Handle> = views
                            .iter()
                            .map(|slot| slot.1)
                            .filter(|h| !h.is_null())
                            .collect();
                        torn(self, &mut views, &mut made);
                        vkDestroyRenderPass(self.device, render_pass, std::ptr::null());
                        (self.extensions.destroy_swapchain)(
                            self.device,
                            swapchain,
                            std::ptr::null(),
                        );
                        (self.extensions.destroy_surface)(self.instance, surface, std::ptr::null());
                        return false;
                    }
                    slot.1 = framebuffer;
                }
                let Some((pipeline, layout)) = self.make_canvas_pipeline(render_pass, None) else {
                    let mut made: Vec<Handle> = views
                        .iter()
                        .map(|slot| slot.1)
                        .filter(|h| !h.is_null())
                        .collect();
                    torn(self, &mut views, &mut made);
                    vkDestroyRenderPass(self.device, render_pass, std::ptr::null());
                    (self.extensions.destroy_swapchain)(self.device, swapchain, std::ptr::null());
                    (self.extensions.destroy_surface)(self.instance, surface, std::ptr::null());
                    return false;
                };
                let mut rendered = Vec::new();
                let semaphore_info = SemaphoreCreateInfo {
                    s_type: 9,
                    next: std::ptr::null(),
                    flags: 0,
                };
                for _ in &views {
                    let mut semaphore: Handle = NULL;
                    if vkCreateSemaphore(
                        self.device,
                        &semaphore_info,
                        std::ptr::null(),
                        &mut semaphore,
                    ) != OK
                        || semaphore.is_null()
                    {
                        for done in rendered.drain(..) {
                            vkDestroySemaphore(self.device, done, std::ptr::null());
                        }
                        vkDestroyPipeline(self.device, pipeline, std::ptr::null());
                        vkDestroyPipelineLayout(self.device, layout, std::ptr::null());
                        let mut made: Vec<Handle> = views
                            .iter()
                            .map(|slot| slot.1)
                            .filter(|h| !h.is_null())
                            .collect();
                        torn(self, &mut views, &mut made);
                        vkDestroyRenderPass(self.device, render_pass, std::ptr::null());
                        (self.extensions.destroy_swapchain)(
                            self.device,
                            swapchain,
                            std::ptr::null(),
                        );
                        (self.extensions.destroy_surface)(self.instance, surface, std::ptr::null());
                        return false;
                    }
                    rendered.push(semaphore);
                }
                self.log(&format!(
                    "vulkan: images of {width}x{height}, turn {turn:?}"
                ));
                self.swapchain = Some(Box::new(Swapchain {
                    handle: swapchain,
                    surface,
                    extent,
                    turn,
                    views,
                    rendered,
                    render_pass,
                    pipeline,
                    layout,
                    format,
                    scene: None,
                }));
                true
            }
        }

        /// The pipeline of the shapes and sprites, with `depth` for the pass
        /// that has a depth buffer.
        // SAFETY: same contract as `make_swapchain`.
        unsafe fn make_canvas_pipeline(
            &self,
            render_pass: Handle,
            depth: Option<&scene::DepthState>,
        ) -> Option<(Handle, Handle)> {
            const VERTEX: Spv<1188> = Spv(*include_bytes!("../shaders/canvas_vert.spv"));
            const FRAGMENT: Spv<724> = Spv(*include_bytes!("../shaders/canvas_frag.spv"));
            if self.desc_layout.is_null() {
                return None;
            }
            let attribute = |location, format, offset| VertexAttribute {
                location,
                binding: 0,
                format,
                offset,
            };
            let spec = PipelineSpec {
                name: "canvas",
                vertex: &VERTEX.0,
                fragment: &FRAGMENT.0,
                bindings: &[VertexBinding {
                    binding: 0,
                    stride: Vertex::SIZE as u32,
                    input_rate: 0,
                }],
                attributes: &[
                    attribute(0, FLOATS_2, 0),
                    attribute(1, FLOATS_4, 8),
                    attribute(2, FLOATS_2, 24),
                ],
                cull_mode: 0,
                depth,
                sets: &[self.desc_layout],
                push_constant_bytes: 0,
            };
            // SAFETY: as this function.
            unsafe { self.make_pipeline(render_pass, &spec) }
        }

        // SAFETY: same contract as `make_swapchain`.
        unsafe fn make_pipeline(
            &self,
            render_pass: Handle,
            spec: &PipelineSpec<'_>,
        ) -> Option<(Handle, Handle)> {
            // SAFETY: shader bytes are the checked-in SPIR-V; every create
            // is checked and a failure destroys what was made.
            unsafe {
                // Stage and VkResult on failure: what the driver
                // rejected is the first thing a device report shows.
                let shader = |bytes: &[u8], stage: &str| -> Option<Handle> {
                    if !bytes.len().is_multiple_of(4) || bytes.is_empty() {
                        return None;
                    }
                    #[repr(C)]
                    struct ShaderModuleCreateInfo {
                        s_type: i32,
                        next: *const c_void,
                        flags: u32,
                        code_size: usize,
                        code: *const u8,
                    }
                    let info = ShaderModuleCreateInfo {
                        s_type: 16,
                        next: std::ptr::null(),
                        flags: 0,
                        code_size: bytes.len(),
                        code: bytes.as_ptr(),
                    };
                    let mut module: Handle = NULL;
                    let made = vkCreateShaderModule(
                        self.device,
                        &info as *const ShaderModuleCreateInfo as *const c_void,
                        std::ptr::null(),
                        &mut module,
                    );
                    if made != OK || module.is_null() {
                        crate::jni::log_line(&format!(
                            "vulkan: {} {stage} shader module failed VkResult={made}",
                            spec.name
                        ));
                        return None;
                    }
                    Some(module)
                };
                let vert = shader(spec.vertex, "vertex")?;
                let frag = match shader(spec.fragment, "fragment") {
                    Some(frag) => frag,
                    None => {
                        vkDestroyShaderModule(self.device, vert, std::ptr::null());
                        return None;
                    }
                };
                let fail = |device: Handle, vert: Handle, frag: Handle| {
                    vkDestroyShaderModule(device, vert, std::ptr::null());
                    vkDestroyShaderModule(device, frag, std::ptr::null());
                };
                let stages = [
                    ShaderStageCreateInfo {
                        s_type: 18,
                        next: std::ptr::null(),
                        flags: 0,
                        stage: STAGE_VERTEX,
                        module: vert,
                        name: c"main".as_ptr().cast::<i8>(),
                        specialization: std::ptr::null(),
                    },
                    ShaderStageCreateInfo {
                        s_type: 18,
                        next: std::ptr::null(),
                        flags: 0,
                        stage: STAGE_FRAGMENT,
                        module: frag,
                        name: c"main".as_ptr().cast::<i8>(),
                        specialization: std::ptr::null(),
                    },
                ];
                let vertex_input = VertexInputState {
                    s_type: 19,
                    next: std::ptr::null(),
                    flags: 0,
                    binding_count: spec.bindings.len() as u32,
                    bindings: spec.bindings.as_ptr(),
                    attribute_count: spec.attributes.len() as u32,
                    attributes: spec.attributes.as_ptr(),
                };
                let assembly = InputAssemblyState {
                    s_type: 20,
                    next: std::ptr::null(),
                    flags: 0,
                    topology: 3,
                    primitive_restart: 0,
                };
                let viewport_state = ViewportState {
                    s_type: 22,
                    next: std::ptr::null(),
                    flags: 0,
                    viewport_count: 1,
                    viewports: std::ptr::null(),
                    scissor_count: 1,
                    scissors: std::ptr::null(),
                };
                let rasterization = RasterizationState {
                    s_type: 23,
                    next: std::ptr::null(),
                    flags: 0,
                    depth_clamp: 0,
                    discard: 0,
                    polygon_mode: 0,
                    cull_mode: spec.cull_mode,
                    front_face: 0,
                    depth_bias_enable: 0,
                    depth_bias_constant: 0.0,
                    depth_bias_clamp: 0.0,
                    depth_bias_slope: 0.0,
                    line_width: 1.0,
                };
                let multisample = MultisampleState {
                    s_type: 24,
                    next: std::ptr::null(),
                    flags: 0,
                    samples: 1,
                    sample_shading: 0,
                    min_sample_shading: 1.0,
                    sample_mask: std::ptr::null(),
                    alpha_to_coverage: 0,
                    alpha_to_one: 0,
                };
                let blend_attachment = ColorBlendAttachment {
                    blend_enable: 1,
                    src_color_blend: 6,
                    dst_color_blend: 7,
                    color_blend_op: 0,
                    src_alpha_blend: 6,
                    dst_alpha_blend: 7,
                    alpha_blend_op: 0,
                    color_write_mask: 0xf,
                };
                let color_blend = ColorBlendState {
                    s_type: 26,
                    next: std::ptr::null(),
                    flags: 0,
                    logic_op_enable: 0,
                    logic_op: 0,
                    attachment_count: 1,
                    attachments: &blend_attachment,
                    blend_constants: [0.0; 4],
                };
                let dynamics = [0i32, 1i32];
                let dynamic = DynamicState {
                    s_type: 27,
                    next: std::ptr::null(),
                    flags: 0,
                    dynamic_count: 2,
                    dynamics: dynamics.as_ptr(),
                };
                let push_constants = PushConstantRange {
                    stage_flags: STAGE_VERTEX as u32,
                    offset: 0,
                    size: spec.push_constant_bytes,
                };
                let layout_info = PipelineLayoutCreateInfo {
                    s_type: 30,
                    next: std::ptr::null(),
                    flags: 0,
                    set_layout_count: spec.sets.len() as u32,
                    set_layouts: spec.sets.as_ptr(),
                    push_constant_count: u32::from(spec.push_constant_bytes > 0),
                    push_constants: &push_constants,
                };
                let mut layout: Handle = NULL;
                let made = vkCreatePipelineLayout(
                    self.device,
                    &layout_info,
                    std::ptr::null(),
                    &mut layout,
                );
                if made != OK || layout.is_null() {
                    crate::jni::log_line(&format!(
                        "vulkan: {} pipeline layout failed VkResult={made}",
                        spec.name
                    ));
                    fail(self.device, vert, frag);
                    return None;
                }
                let info = PipelineShaderStageState {
                    s_type: 28,
                    next: std::ptr::null(),
                    flags: 0,
                    stage_count: 2,
                    stages: stages.as_ptr(),
                    vertex_input: &vertex_input,
                    input_assembly: &assembly,
                    tessellation: std::ptr::null(),
                    viewport: &viewport_state,
                    rasterization: &rasterization,
                    multisample: &multisample,
                    depth_stencil: spec.depth.map_or(std::ptr::null(), std::ptr::from_ref),
                    color_blend: &color_blend,
                    dynamic: &dynamic,
                    layout,
                    render_pass,
                    subpass: 0,
                    base_pipeline_handle: NULL,
                    base_pipeline_index: -1,
                };
                let mut pipeline: Handle = NULL;
                let created = vkCreateGraphicsPipelines(
                    self.device,
                    NULL,
                    1,
                    &info,
                    std::ptr::null(),
                    &mut pipeline,
                );
                fail(self.device, vert, frag);
                if created != OK || pipeline.is_null() {
                    crate::jni::log_line(&format!(
                        "vulkan: {} pipeline failed VkResult={created}",
                        spec.name
                    ));
                    vkDestroyPipelineLayout(self.device, layout, std::ptr::null());
                    return None;
                }
                Some((pipeline, layout))
            }
        }

        // SAFETY: same contract as `make_swapchain`.
        unsafe fn make_frame(&mut self) -> bool {
            // SAFETY: everything is built in locals first; a failure
            // destroys what this attempt made and leaves the fields
            // null, so draw never sees a half-made frame and the next
            // prepare retries from nothing.
            unsafe {
                if !self.pool.is_null()
                    && !self.commands.is_null()
                    && !self.upload_commands.is_null()
                    && !self.vertex_buffer.is_null()
                    && !self.desc_pool.is_null()
                {
                    return self.make_sync();
                }
                self.drop_sync();
                self.drop_descriptors();
                if !self.pool.is_null() {
                    vkDestroyCommandPool(self.device, self.pool, std::ptr::null());
                    self.pool = NULL;
                    self.commands = NULL;
                    self.upload_commands = NULL;
                }
                if !self.vertex_buffer.is_null() {
                    if !self.vertex_mapped.is_null() {
                        vkUnmapMemory(self.device, self.vertex_memory);
                        self.vertex_mapped = std::ptr::null_mut();
                    }
                    vkDestroyBuffer(self.device, self.vertex_buffer, std::ptr::null());
                    self.vertex_buffer = NULL;
                }
                if !self.vertex_memory.is_null() {
                    vkFreeMemory(self.device, self.vertex_memory, std::ptr::null());
                    self.vertex_memory = NULL;
                }
                let pool_info = CommandPoolCreateInfo {
                    s_type: 39,
                    next: std::ptr::null(),
                    flags: 0x2,
                    queue_family_index: self.family,
                };
                let mut pool: Handle = NULL;
                if vkCreateCommandPool(self.device, &pool_info, std::ptr::null(), &mut pool) != OK
                    || pool.is_null()
                {
                    return false;
                }
                let alloc = CommandBufferAllocateInfo {
                    s_type: 40,
                    next: std::ptr::null(),
                    command_pool: pool,
                    level: 0,
                    count: 1,
                };
                let mut commands: Handle = NULL;
                if vkAllocateCommandBuffers(self.device, &alloc, &mut commands) != OK
                    || commands.is_null()
                {
                    vkDestroyCommandPool(self.device, pool, std::ptr::null());
                    return false;
                }
                let mut upload_commands: Handle = NULL;
                if vkAllocateCommandBuffers(self.device, &alloc, &mut upload_commands) != OK
                    || upload_commands.is_null()
                {
                    vkDestroyCommandPool(self.device, pool, std::ptr::null());
                    return false;
                }
                let buffer_info = BufferCreateInfo {
                    s_type: 12,
                    next: std::ptr::null(),
                    flags: 0,
                    size: (MAX_VERTICES * Vertex::SIZE) as u64,
                    usage: super::USAGE_VERTEX_BUFFER,
                    sharing_mode: 0,
                    queue_family_index_count: 0,
                    queue_family_indices: std::ptr::null(),
                };
                let mut buffer: Handle = NULL;
                if vkCreateBuffer(self.device, &buffer_info, std::ptr::null(), &mut buffer) != OK
                    || buffer.is_null()
                {
                    vkDestroyCommandPool(self.device, pool, std::ptr::null());
                    return false;
                }
                let mut requirements: MemoryRequirements = std::mem::zeroed();
                vkGetBufferMemoryRequirements(self.device, buffer, &mut requirements);
                let mut properties: MemoryProperties = std::mem::zeroed();
                vkGetPhysicalDeviceMemoryProperties(self.physical, &mut properties);
                let host = (0..properties.type_count.min(32) as usize).find(|index| {
                    requirements.memory_type_bits & (1u32 << index) != 0
                        && properties.types[*index].property_flags & 0x6 == 0x6
                });
                let Some(index) = host else {
                    vkDestroyBuffer(self.device, buffer, std::ptr::null());
                    vkDestroyCommandPool(self.device, pool, std::ptr::null());
                    return false;
                };
                let mem_info = MemoryAllocateInfo {
                    s_type: 5,
                    next: std::ptr::null(),
                    allocation_size: requirements.size,
                    memory_type_index: index as u32,
                };
                let mut memory: Handle = NULL;
                if vkAllocateMemory(self.device, &mem_info, std::ptr::null(), &mut memory) != OK
                    || memory.is_null()
                {
                    vkDestroyBuffer(self.device, buffer, std::ptr::null());
                    vkDestroyCommandPool(self.device, pool, std::ptr::null());
                    return false;
                }
                if vkBindBufferMemory(self.device, buffer, memory, 0) != OK {
                    vkFreeMemory(self.device, memory, std::ptr::null());
                    vkDestroyBuffer(self.device, buffer, std::ptr::null());
                    vkDestroyCommandPool(self.device, pool, std::ptr::null());
                    return false;
                }
                let mut mapped: *mut c_void = std::ptr::null_mut();
                if vkMapMemory(self.device, memory, 0, u64::MAX, 0, &mut mapped) != OK
                    || mapped.is_null()
                {
                    vkFreeMemory(self.device, memory, std::ptr::null());
                    vkDestroyBuffer(self.device, buffer, std::ptr::null());
                    vkDestroyCommandPool(self.device, pool, std::ptr::null());
                    return false;
                }
                self.pool = pool;
                self.commands = commands;
                self.upload_commands = upload_commands;
                self.vertex_buffer = buffer;
                self.vertex_memory = memory;
                self.vertex_mapped = mapped;
                if !self.make_textures() {
                    return false;
                }
                self.make_sync()
            }
        }

        // SAFETY: same contract as `make_swapchain`.
        unsafe fn make_sync(&mut self) -> bool {
            // SAFETY: locals first, assigned only when all three exist;
            // the fence starts signaled so the first wait passes.
            unsafe {
                if !self.image_ready.is_null() && !self.fence.is_null() {
                    return true;
                }
                self.drop_sync();
                let info = SemaphoreCreateInfo {
                    s_type: 9,
                    next: std::ptr::null(),
                    flags: 0,
                };
                let mut image_ready: Handle = NULL;
                let mut fence: Handle = NULL;
                if vkCreateSemaphore(self.device, &info, std::ptr::null(), &mut image_ready) != OK
                    || image_ready.is_null()
                {
                    return false;
                }
                let fence_info = FenceCreateInfo {
                    s_type: 8,
                    next: std::ptr::null(),
                    flags: 0x1,
                };
                if vkCreateFence(self.device, &fence_info, std::ptr::null(), &mut fence) != OK
                    || fence.is_null()
                {
                    vkDestroySemaphore(self.device, image_ready, std::ptr::null());
                    return false;
                }
                self.image_ready = image_ready;
                self.fence = fence;
                true
            }
        }

        // SAFETY: same contract as `make_swapchain`.
        unsafe fn drop_sync(&mut self) {
            // SAFETY: nulls are skipped; handles are nulled after use so
            // a second call (or Drop after a failure) is a no-op.
            unsafe {
                if !self.image_ready.is_null() {
                    vkDestroySemaphore(self.device, self.image_ready, std::ptr::null());
                    self.image_ready = NULL;
                }
                if !self.fence.is_null() {
                    vkDestroyFence(self.device, self.fence, std::ptr::null());
                    self.fence = NULL;
                }
            }
        }

        /// The first memory type for `requirements` carrying every
        /// flag in `want`, or `None` (the caller retries with 0).
        fn find_memory(&self, requirements: &MemoryRequirements, want: u32) -> Option<u32> {
            // SAFETY: the physical device is live on this thread.
            unsafe {
                let mut properties: MemoryProperties = std::mem::zeroed();
                vkGetPhysicalDeviceMemoryProperties(self.physical, &mut properties);
                (0..properties.type_count.min(32) as usize)
                    .find(|index| {
                        requirements.memory_type_bits & (1u32 << *index) != 0
                            && properties.types[*index].property_flags & want == want
                    })
                    .map(|index| index as u32)
            }
        }

        // SAFETY: same contract as `make_swapchain`. Creates the
        // descriptor layout, sampler and pool plus the white
        // texture geometry samples, in locals first: a failure
        // drops what this attempt made and leaves the fields null.
        unsafe fn make_textures(&mut self) -> bool {
            // SAFETY: checked creates; handles destroyed once, here
            // or in `drop_descriptors`.
            unsafe {
                if !self.desc_pool.is_null() && !self.sampler.is_null() && self.white.is_some() {
                    return true;
                }
                self.drop_descriptors();
                let binding = DescriptorSetLayoutBinding {
                    binding: 0,
                    descriptor_type: 1,
                    descriptor_count: 1,
                    stage_flags: STAGE_FRAGMENT as u32,
                    immutable_samplers: std::ptr::null(),
                };
                let layout_info = DescriptorSetLayoutCreateInfo {
                    s_type: 32,
                    next: std::ptr::null(),
                    flags: 0,
                    binding_count: 1,
                    bindings: &binding,
                };
                let mut layout: Handle = NULL;
                if vkCreateDescriptorSetLayout(
                    self.device,
                    &layout_info,
                    std::ptr::null(),
                    &mut layout,
                ) != OK
                    || layout.is_null()
                {
                    return false;
                }
                self.desc_layout = layout;
                let sampler_info = SamplerCreateInfo {
                    s_type: 31,
                    next: std::ptr::null(),
                    flags: 0,
                    mag_filter: 0,
                    min_filter: 0,
                    mipmap_mode: 0,
                    address_mode_u: 2,
                    address_mode_v: 2,
                    address_mode_w: 2,
                    mip_lod_bias: 0.0,
                    anisotropy_enable: 0,
                    max_anisotropy: 1.0,
                    compare_enable: 0,
                    compare_op: 0,
                    min_lod: 0.0,
                    max_lod: 0.0,
                    border_color: 0,
                    unnormalized_coordinates: 0,
                };
                let mut sampler: Handle = NULL;
                if vkCreateSampler(self.device, &sampler_info, std::ptr::null(), &mut sampler) != OK
                    || sampler.is_null()
                {
                    self.drop_descriptors();
                    return false;
                }
                self.sampler = sampler;
                // FREE_DESCRIPTOR_SET: an evicted texture releases
                // its set back to the pool.
                let sizes = [DescriptorPoolSize {
                    descriptor_type: 1,
                    descriptor_count: (MAX_TEXTURES + 1) as u32,
                }];
                let pool_info = DescriptorPoolCreateInfo {
                    s_type: 33,
                    next: std::ptr::null(),
                    flags: 0x1,
                    max_sets: (MAX_TEXTURES + 1) as u32,
                    pool_size_count: 1,
                    pool_sizes: sizes.as_ptr(),
                };
                let mut pool: Handle = NULL;
                if vkCreateDescriptorPool(self.device, &pool_info, std::ptr::null(), &mut pool)
                    != OK
                    || pool.is_null()
                {
                    self.drop_descriptors();
                    return false;
                }
                self.desc_pool = pool;
                match self.make_texture_entry(TextureKey::WHITE, &[0xFFFF_FFFF]) {
                    Some(white) => {
                        self.white = Some(Box::new(white));
                        true
                    }
                    None => {
                        self.drop_descriptors();
                        false
                    }
                }
            }
        }

        // SAFETY: same contract as `make_swapchain`; drops every
        // texture and the descriptor objects behind them.
        unsafe fn drop_descriptors(&mut self) {
            // SAFETY: the device is idle first, so no set is freed
            // under a pending draw; null fields are skipped. The
            // idle's result goes unchecked on purpose: teardown
            // proceeds regardless (on a lost device the destroys
            // are driver-tolerated no-ops), with no retry loop.
            unsafe {
                if self.device.is_null() {
                    return;
                }
                vkDeviceWaitIdle(self.device);
                for entry in std::mem::take(&mut self.textures) {
                    self.destroy_entry_handles(&entry);
                }
                if let Some(white) = self.white.take() {
                    self.destroy_entry_handles(&white);
                }
                self.cache.clear();
                if !self.desc_pool.is_null() {
                    vkDestroyDescriptorPool(self.device, self.desc_pool, std::ptr::null());
                    self.desc_pool = NULL;
                }
                if !self.sampler.is_null() {
                    vkDestroySampler(self.device, self.sampler, std::ptr::null());
                    self.sampler = NULL;
                }
                if !self.desc_layout.is_null() {
                    vkDestroyDescriptorSetLayout(self.device, self.desc_layout, std::ptr::null());
                    self.desc_layout = NULL;
                }
            }
        }

        // SAFETY: same contract; `entry` is owned by the caller.
        unsafe fn destroy_entry_handles(&self, entry: &TextureEntry) {
            // SAFETY: each handle non-null is destroyed once, here.
            unsafe {
                if !self.desc_pool.is_null() && !entry.set.is_null() {
                    vkFreeDescriptorSets(self.device, self.desc_pool, 1, &entry.set);
                }
                if !entry.view.is_null() {
                    vkDestroyImageView(self.device, entry.view, std::ptr::null());
                }
                if !entry.image.is_null() {
                    vkDestroyImage(self.device, entry.image, std::ptr::null());
                }
                if !entry.memory.is_null() {
                    vkFreeMemory(self.device, entry.memory, std::ptr::null());
                }
            }
        }

        // SAFETY: same contract. Evicts one cached texture: the
        // device idles first (the frame before it was fenced, and
        // the frame naming it has not been recorded), then its
        // handles die and the pure cache forgets it.
        unsafe fn destroy_texture(&mut self, key: TextureKey) {
            // SAFETY: as above. The idle's result is unchecked as
            // in the drop paths: eviction proceeds either way.
            unsafe {
                vkDeviceWaitIdle(self.device);
                if let Some(at) = self.textures.iter().position(|entry| entry.key == key) {
                    let entry = self.textures.remove(at);
                    self.destroy_entry_handles(&entry);
                }
                self.cache.remove(key);
            }
        }

        // SAFETY: same contract. Uploads `pixels` (each `0xAARRGGBB`)
        // as a B8G8R8A8 image — the words' own little-endian bytes
        // are already B, G, R, A — and returns its entry, or `None`
        // having destroyed whatever this attempt made.
        unsafe fn make_texture_entry(
            &mut self,
            key: TextureKey,
            pixels: &[u32],
        ) -> Option<TextureEntry> {
            // SAFETY: every create is checked; the staging buffer
            // and any partial texture are destroyed on failure.
            unsafe {
                if self.upload_commands.is_null()
                    || pixels.is_empty()
                    || key.columns == 0
                    || key.rows == 0
                {
                    return None;
                }
                let device = self.device;
                let mut staging: Handle = NULL;
                let mut staging_memory: Handle = NULL;
                let mut image: Handle = NULL;
                let mut memory: Handle = NULL;
                let mut view: Handle = NULL;
                let mut set: Handle = NULL;
                let bytes = (pixels.len() * 4) as u64;
                let fail = |image: Handle,
                            memory: Handle,
                            view: Handle,
                            set: Handle,
                            staging: Handle,
                            staging_memory: Handle,
                            pool: Handle| {
                    if !pool.is_null() && !set.is_null() {
                        vkFreeDescriptorSets(device, pool, 1, &set);
                    }
                    if !view.is_null() {
                        vkDestroyImageView(device, view, std::ptr::null());
                    }
                    if !image.is_null() {
                        vkDestroyImage(device, image, std::ptr::null());
                    }
                    if !memory.is_null() {
                        vkFreeMemory(device, memory, std::ptr::null());
                    }
                    if !staging.is_null() {
                        vkDestroyBuffer(device, staging, std::ptr::null());
                    }
                    if !staging_memory.is_null() {
                        vkFreeMemory(device, staging_memory, std::ptr::null());
                    }
                };
                let buffer_info = BufferCreateInfo {
                    s_type: 12,
                    next: std::ptr::null(),
                    flags: 0,
                    size: bytes,
                    usage: 0x1,
                    sharing_mode: 0,
                    queue_family_index_count: 0,
                    queue_family_indices: std::ptr::null(),
                };
                if vkCreateBuffer(device, &buffer_info, std::ptr::null(), &mut staging) != OK
                    || staging.is_null()
                {
                    return None;
                }
                let mut requirements: MemoryRequirements = std::mem::zeroed();
                vkGetBufferMemoryRequirements(device, staging, &mut requirements);
                let Some(host) = self
                    .find_memory(&requirements, 0x6)
                    .or_else(|| self.find_memory(&requirements, 0))
                else {
                    fail(
                        image,
                        memory,
                        view,
                        set,
                        staging,
                        staging_memory,
                        self.desc_pool,
                    );
                    return None;
                };
                let mem_info = MemoryAllocateInfo {
                    s_type: 5,
                    next: std::ptr::null(),
                    allocation_size: requirements.size,
                    memory_type_index: host,
                };
                if vkAllocateMemory(device, &mem_info, std::ptr::null(), &mut staging_memory) != OK
                    || staging_memory.is_null()
                {
                    fail(
                        image,
                        memory,
                        view,
                        set,
                        staging,
                        staging_memory,
                        self.desc_pool,
                    );
                    return None;
                }
                if vkBindBufferMemory(device, staging, staging_memory, 0) != OK {
                    fail(
                        image,
                        memory,
                        view,
                        set,
                        staging,
                        staging_memory,
                        self.desc_pool,
                    );
                    return None;
                }
                let mut mapped: *mut c_void = std::ptr::null_mut();
                if vkMapMemory(device, staging_memory, 0, u64::MAX, 0, &mut mapped) != OK
                    || mapped.is_null()
                {
                    fail(
                        image,
                        memory,
                        view,
                        set,
                        staging,
                        staging_memory,
                        self.desc_pool,
                    );
                    return None;
                }
                std::ptr::copy_nonoverlapping(
                    pixels.as_ptr().cast::<u8>(),
                    mapped.cast::<u8>(),
                    pixels.len() * 4,
                );
                vkUnmapMemory(device, staging_memory);
                let image_info = ImageCreateInfo {
                    s_type: 14,
                    next: std::ptr::null(),
                    flags: 0,
                    image_type: 1,
                    format: 44,
                    extent: Extent3d {
                        width: key.columns,
                        height: key.rows,
                        depth: 1,
                    },
                    mip_levels: 1,
                    array_layers: 1,
                    samples: 1,
                    tiling: 0,
                    usage: 0x2 | 0x4,
                    sharing_mode: 0,
                    queue_family_index_count: 0,
                    queue_family_indices: std::ptr::null(),
                    initial_layout: 0,
                };
                if vkCreateImage(device, &image_info, std::ptr::null(), &mut image) != OK
                    || image.is_null()
                {
                    fail(
                        image,
                        memory,
                        view,
                        set,
                        staging,
                        staging_memory,
                        self.desc_pool,
                    );
                    return None;
                }
                let mut img_requirements: MemoryRequirements = std::mem::zeroed();
                vkGetImageMemoryRequirements(device, image, &mut img_requirements);
                let Some(local) = self
                    .find_memory(&img_requirements, 0x1)
                    .or_else(|| self.find_memory(&img_requirements, 0))
                else {
                    fail(
                        image,
                        memory,
                        view,
                        set,
                        staging,
                        staging_memory,
                        self.desc_pool,
                    );
                    return None;
                };
                let img_mem_info = MemoryAllocateInfo {
                    s_type: 5,
                    next: std::ptr::null(),
                    allocation_size: img_requirements.size,
                    memory_type_index: local,
                };
                if vkAllocateMemory(device, &img_mem_info, std::ptr::null(), &mut memory) != OK
                    || memory.is_null()
                    || vkBindImageMemory(device, image, memory, 0) != OK
                {
                    fail(
                        image,
                        memory,
                        view,
                        set,
                        staging,
                        staging_memory,
                        self.desc_pool,
                    );
                    return None;
                }
                let commands = self.upload_commands;
                if vkResetCommandBuffer(commands, 0) != OK {
                    fail(
                        image,
                        memory,
                        view,
                        set,
                        staging,
                        staging_memory,
                        self.desc_pool,
                    );
                    return None;
                }
                let begin = CommandBufferBeginInfo {
                    s_type: 42,
                    next: std::ptr::null(),
                    flags: 0,
                    inheritance: std::ptr::null(),
                };
                if vkBeginCommandBuffer(commands, &begin) != OK {
                    fail(
                        image,
                        memory,
                        view,
                        set,
                        staging,
                        staging_memory,
                        self.desc_pool,
                    );
                    return None;
                }
                let range = SubresourceRange {
                    aspect_mask: 0x1,
                    base_mip_level: 0,
                    level_count: 1,
                    base_array_layer: 0,
                    layer_count: 1,
                };
                let first = ImageMemoryBarrier {
                    s_type: 45,
                    next: std::ptr::null(),
                    src_access_mask: 0,
                    dst_access_mask: 0x1000,
                    old_layout: 0,
                    new_layout: 7,
                    src_queue_family_index: 0xFFFF_FFFF,
                    dst_queue_family_index: 0xFFFF_FFFF,
                    image,
                    subresource_range: range,
                };
                vkCmdPipelineBarrier(
                    commands,
                    0x1,
                    0x1000,
                    0,
                    0,
                    std::ptr::null(),
                    0,
                    std::ptr::null(),
                    1,
                    &first,
                );
                let copy = BufferImageCopy {
                    buffer_offset: 0,
                    buffer_row_length: 0,
                    buffer_image_height: 0,
                    image_subresource: SubresourceLayers {
                        aspect_mask: 0x1,
                        mip_level: 0,
                        base_array_layer: 0,
                        layer_count: 1,
                    },
                    image_offset: Offset3d { x: 0, y: 0, z: 0 },
                    image_extent: Extent3d {
                        width: key.columns,
                        height: key.rows,
                        depth: 1,
                    },
                };
                vkCmdCopyBufferToImage(commands, staging, image, 7, 1, &copy);
                let second = ImageMemoryBarrier {
                    s_type: 45,
                    next: std::ptr::null(),
                    src_access_mask: 0x1000,
                    dst_access_mask: 0x20,
                    old_layout: 7,
                    new_layout: 5,
                    src_queue_family_index: 0xFFFF_FFFF,
                    dst_queue_family_index: 0xFFFF_FFFF,
                    image,
                    subresource_range: range,
                };
                vkCmdPipelineBarrier(
                    commands,
                    0x1000,
                    0x80,
                    0,
                    0,
                    std::ptr::null(),
                    0,
                    std::ptr::null(),
                    1,
                    &second,
                );
                if vkEndCommandBuffer(commands) != OK {
                    fail(
                        image,
                        memory,
                        view,
                        set,
                        staging,
                        staging_memory,
                        self.desc_pool,
                    );
                    return None;
                }
                let submit = SubmitInfo {
                    s_type: 4,
                    next: std::ptr::null(),
                    wait_count: 0,
                    waits: std::ptr::null(),
                    wait_stages: std::ptr::null(),
                    command_count: 1,
                    commands: &commands,
                    signal_count: 0,
                    signals: std::ptr::null(),
                };
                if vkQueueSubmit(self.queue, 1, &submit, NULL) != OK {
                    fail(
                        image,
                        memory,
                        view,
                        set,
                        staging,
                        staging_memory,
                        self.desc_pool,
                    );
                    return None;
                }
                if vkDeviceWaitIdle(device) != OK {
                    // The copy may still be in flight on a lost
                    // device: destroying the staging buffer, the
                    // image or its memory underneath it is unsafe,
                    // so the handles are leaked (refs dropped,
                    // nothing freed) and the upload simply fails,
                    // which falls back to the Java painter.
                    return None;
                }
                let view_info = ImageViewCreateInfo {
                    s_type: 15,
                    next: std::ptr::null(),
                    flags: 0,
                    image,
                    view_type: 1,
                    format: 44,
                    components: super::TEXTURE_COMPONENTS,
                    subresource_range: [0x1, 0, 1, 0, 1],
                };
                if vkCreateImageView(device, &view_info, std::ptr::null(), &mut view) != OK
                    || view.is_null()
                {
                    fail(
                        image,
                        memory,
                        view,
                        set,
                        staging,
                        staging_memory,
                        self.desc_pool,
                    );
                    return None;
                }
                let alloc_info = DescriptorSetAllocateInfo {
                    s_type: 34,
                    next: std::ptr::null(),
                    descriptor_pool: self.desc_pool,
                    descriptor_set_count: 1,
                    set_layouts: &self.desc_layout,
                };
                if vkAllocateDescriptorSets(device, &alloc_info, &mut set) != OK || set.is_null() {
                    fail(
                        image,
                        memory,
                        view,
                        set,
                        staging,
                        staging_memory,
                        self.desc_pool,
                    );
                    return None;
                }
                let image_info_write = DescriptorImageInfo {
                    sampler: self.sampler,
                    image_view: view,
                    image_layout: 5,
                };
                let write = WriteDescriptorSet {
                    s_type: 35,
                    next: std::ptr::null(),
                    dst_set: set,
                    dst_binding: 0,
                    dst_array_element: 0,
                    descriptor_count: 1,
                    descriptor_type: 1,
                    image_info: &image_info_write,
                    buffer_info: std::ptr::null(),
                    texel_buffer_view: std::ptr::null(),
                };
                vkUpdateDescriptorSets(device, 1, &write, 0, std::ptr::null());
                vkDestroyBuffer(device, staging, std::ptr::null());
                vkFreeMemory(device, staging_memory, std::ptr::null());
                Some(TextureEntry {
                    key,
                    image,
                    memory,
                    view,
                    set,
                })
            }
        }

        // SAFETY: same contract. Makes every texture `batch`
        // samples resident, evicting by the pure cache's plan.
        // `false` leaves the cache consistent (evictions already
        // destroyed and forgotten, inserts only on success) and
        // the caller falls back without taking the frame: the
        // run loop's `fallback` turns Vulkan off for the rest of
        // the session, it does not skip this frame alone — later
        // frames the cache could hold also go to Java until the
        // program asks again or a new run begins.
        unsafe fn ensure_textures(
            &mut self,
            batch: &Batch,
            images: &BTreeMap<u32, std::sync::Arc<Image>>,
        ) -> std::result::Result<(), &'static str> {
            // SAFETY: uploads and evictions are the checked steps
            // above; the image map is the frame's own.
            unsafe {
                let protected = batch.texture_keys();
                // Count first, before any eviction (each idles
                // the device) or upload: a frame sampling more
                // textures than the cache holds is refused whole.
                if protected.len() > MAX_TEXTURES {
                    return Err("more images in a frame than the cache holds");
                }
                if self.white.is_none() && !self.make_textures() {
                    return Err("texture setup failed");
                }
                let mut churns = 0u32;
                for key in &protected {
                    // Defensive dedupe: a resident entry is used
                    // as it stands, never uploaded a second time
                    // beside (and orphaning) the first.
                    if self.textures.iter().any(|entry| entry.key == *key) {
                        self.cache.touch(*key);
                        continue;
                    }
                    // Heal a bookkeeping slip before planning: a
                    // key the cache holds without handles is a miss.
                    self.cache.remove(*key);
                    let Some(image) = images.get(&key.id) else {
                        return Err("an image of the frame is missing");
                    };
                    let token = image.token();
                    if token != key.token
                        || key.columns != image.columns as u32
                        || key.rows != image.rows() as u32
                    {
                        return Err("an image of the frame is another one");
                    }
                    let bytes = TextureCache::key_bytes(*key);
                    let Some(evict) = self.cache.plan_insert(*key, bytes, &protected) else {
                        return Err("the images of a frame do not fit the cache");
                    };
                    for old in evict {
                        self.destroy_texture(old);
                        churns += 1;
                    }
                    match self.make_texture_entry(*key, &image.pixels) {
                        Some(entry) => {
                            self.textures.push(entry);
                            self.cache.insert(*key, bytes);
                            churns += 1;
                        }
                        None => return Err("an image did not upload"),
                    }
                }
                if self.thrash.note(churns > 0) {
                    return Err("texture cache thrashing");
                }
                Ok(())
            }
        }

        // SAFETY: same contract as `make_swapchain`; `batch` fits the
        // bounded vertex buffer by construction.
        unsafe fn draw(&mut self, batch: &Batch, scene: Option<&Drawn>) -> DrawOutcome {
            // SAFETY: waits are bounded and checked; a failed command
            // path reports Fallback so the caller rebuilds sync objects
            // instead of reusing possibly-signaled semaphores.
            unsafe {
                use super::DrawOutcome::{Fallback, Presented, PresentedRecreate, Recreate, Skip};
                if self.commands.is_null() || self.fence.is_null() || self.vertex_mapped.is_null() {
                    return Fallback;
                }
                let Some(swapchain) = self.swapchain.as_deref() else {
                    return Fallback;
                };
                let target = match (scene, swapchain.scene.as_ref()) {
                    (None, _) => None,
                    (Some(scene), Some(target)) => Some((scene, target)),
                    (Some(_), None) => return Fallback,
                };
                if vkWaitForFences(self.device, 1, &self.fence, 1, WAIT_NS) != OK {
                    return Fallback;
                }
                // Every run's set must be resident before acquiring an
                // image: pure bookkeeping, and a miss here has spent
                // nothing yet. The caller ensured them pre-take; a
                // miss is a bookkeeping slip, so fall back rather
                // than draw with a stale handle.
                let white = match self.white.as_deref() {
                    Some(white) => white.set,
                    None => return Fallback,
                };
                let mut run_sets: Vec<Handle> = Vec::with_capacity(batch.runs.len());
                for run in &batch.runs {
                    let set = match run.texture {
                        None => white,
                        Some(key) => match self.textures.iter().find(|e| e.key == key) {
                            Some(entry) => entry.set,
                            None => return Fallback,
                        },
                    };
                    run_sets.push(set);
                }
                let mut image = 0u32;
                let acquired = classify_acquire((self.extensions.acquire_next_image)(
                    self.device,
                    swapchain.handle,
                    WAIT_NS,
                    self.image_ready,
                    NULL,
                    &mut image,
                ));
                let suboptimal = acquired == PresentedRecreate;
                match acquired {
                    Presented | PresentedRecreate => {}
                    Skip => return Skip,
                    Recreate => return Recreate,
                    Fallback => return Fallback,
                }
                if image as usize >= swapchain.views.len() {
                    return Fallback;
                }
                let mapped = self.vertex_mapped.cast::<Vertex>();
                for (at, vertex) in batch.vertices.iter().enumerate() {
                    mapped.add(at).write(Vertex {
                        position: swapchain.turn.place(vertex.position),
                        ..*vertex
                    });
                }
                if vkResetCommandBuffer(self.commands, 0) != OK {
                    return Fallback;
                }
                let begin = CommandBufferBeginInfo {
                    s_type: 42,
                    next: std::ptr::null(),
                    flags: 0,
                    inheritance: std::ptr::null(),
                };
                if vkBeginCommandBuffer(self.commands, &begin) != OK {
                    return Fallback;
                }
                let (render_pass, framebuffer, pipeline, layout) = match target {
                    None => (
                        swapchain.render_pass,
                        swapchain.views[image as usize].1,
                        swapchain.pipeline,
                        swapchain.layout,
                    ),
                    Some((_, target)) => target.pass(image as usize),
                };
                let clears = [ClearValue { color: batch.clear }, scene::CLEAR_DEPTH];
                let begin_pass = RenderPassBeginInfo {
                    s_type: 43,
                    next: std::ptr::null(),
                    render_pass,
                    framebuffer,
                    render_area_offset: [0, 0],
                    render_area_extent: swapchain.extent,
                    clear_value_count: if target.is_some() { 2 } else { 1 },
                    clear_values: clears.as_ptr(),
                };
                vkCmdBeginRenderPass(self.commands, &begin_pass, 0);
                let viewport = Viewport {
                    x: 0.0,
                    y: 0.0,
                    width: swapchain.extent.width as f32,
                    height: swapchain.extent.height as f32,
                    min_depth: 0.0,
                    max_depth: 1.0,
                };
                vkCmdSetViewport(self.commands, 0, 1, &viewport);
                let scissor = Rect2d {
                    offset: [0, 0],
                    extent: swapchain.extent,
                };
                vkCmdSetScissor(self.commands, 0, 1, &scissor);
                if let Some((scene, target)) = target {
                    self.draw_scene(scene, target, swapchain);
                }
                vkCmdBindPipeline(self.commands, 0, pipeline);
                let offset = 0u64;
                vkCmdBindVertexBuffers(self.commands, 0, 1, &self.vertex_buffer, &offset);
                for (run, set) in batch.runs.iter().zip(run_sets.iter()) {
                    vkCmdBindDescriptorSets(
                        self.commands,
                        0,
                        layout,
                        0,
                        1,
                        set,
                        0,
                        std::ptr::null(),
                    );
                    vkCmdDraw(self.commands, run.count, 1, run.first, 0);
                }
                vkCmdEndRenderPass(self.commands);
                if vkEndCommandBuffer(self.commands) != OK {
                    return Fallback;
                }
                let rendered = swapchain.rendered[image as usize];
                let stage = 0x400u32;
                let submit = SubmitInfo {
                    s_type: 4,
                    next: std::ptr::null(),
                    wait_count: 1,
                    waits: &self.image_ready,
                    wait_stages: &stage,
                    command_count: 1,
                    commands: &self.commands,
                    signal_count: 1,
                    signals: &rendered,
                };
                if vkResetFences(self.device, 1, &self.fence) != OK {
                    return Fallback;
                }
                if vkQueueSubmit(self.queue, 1, &submit, self.fence) != OK {
                    return Fallback;
                }
                let present = PresentInfo {
                    s_type: 1000001001,
                    next: std::ptr::null(),
                    wait_count: 1,
                    waits: &rendered,
                    swapchain_count: 1,
                    swapchains: &swapchain.handle,
                    images: &image,
                    results: std::ptr::null_mut(),
                };
                let outcome = classify_present(
                    (self.extensions.queue_present)(self.queue, &present),
                    suboptimal,
                );
                // One frame in flight: settle before anything is reused.
                // A timeout here means the sync objects are in an
                // unknown state, so they are rebuilt, never reused.
                // The outcome is discarded with it: the frame was
                // presented, but reporting Fallback turns Vulkan
                // off, this superseded frame is the one lost to
                // the timeout, and the next frame Java draws
                // replaces it on the screen.
                if vkWaitForFences(self.device, 1, &self.fence, 1, WAIT_NS) != OK {
                    return Fallback;
                }
                outcome
            }
        }

        // SAFETY: same contract as `make_swapchain`.
        unsafe fn drop_swapchain(&mut self) {
            // SAFETY: the device is idle first; handles are dropped once.
            // The idle checks nothing: a lost device still tears
            // down here, the destroys are no-ops for it, and no
            // retry waits on a device that may never answer.
            unsafe {
                vkDeviceWaitIdle(self.device);
                if let Some(mut swapchain) = self.swapchain.take() {
                    if let Some(scene) = swapchain.scene.take() {
                        self.destroy_scene_target(&scene);
                    }
                    for semaphore in &swapchain.rendered {
                        vkDestroySemaphore(self.device, *semaphore, std::ptr::null());
                    }
                    for (view, framebuffer) in &swapchain.views {
                        vkDestroyFramebuffer(self.device, *framebuffer, std::ptr::null());
                        vkDestroyImageView(self.device, *view, std::ptr::null());
                    }
                    vkDestroyPipeline(self.device, swapchain.pipeline, std::ptr::null());
                    vkDestroyPipelineLayout(self.device, swapchain.layout, std::ptr::null());
                    vkDestroyRenderPass(self.device, swapchain.render_pass, std::ptr::null());
                    (self.extensions.destroy_swapchain)(
                        self.device,
                        swapchain.handle,
                        std::ptr::null(),
                    );
                    (self.extensions.destroy_surface)(
                        self.instance,
                        swapchain.surface,
                        std::ptr::null(),
                    );
                }
            }
        }

        // SAFETY: same contract as `make_swapchain`.
        unsafe fn destroy(&mut self) {
            // SAFETY: called once from Drop (fields are nulled as they
            // are destroyed, so a panic-time Drop after an explicit
            // teardown would still be a no-op). Order: swapchain and
            // its surface first, then the frame, the device, the
            // instance, and only then the window.
            unsafe {
                self.drop_swapchain();
                self.drop_sync();
                self.drop_descriptors();
                self.drop_scene_buffers();
                if !self.vertex_mapped.is_null() {
                    vkUnmapMemory(self.device, self.vertex_memory);
                    self.vertex_mapped = std::ptr::null_mut();
                }
                if !self.vertex_buffer.is_null() {
                    vkDestroyBuffer(self.device, self.vertex_buffer, std::ptr::null());
                    self.vertex_buffer = NULL;
                }
                if !self.vertex_memory.is_null() {
                    vkFreeMemory(self.device, self.vertex_memory, std::ptr::null());
                    self.vertex_memory = NULL;
                }
                if !self.pool.is_null() {
                    // Command buffers die with the pool.
                    vkDestroyCommandPool(self.device, self.pool, std::ptr::null());
                    self.pool = NULL;
                    self.commands = NULL;
                }
                if !self.device.is_null() {
                    vkDestroyDevice(self.device, std::ptr::null());
                    self.device = NULL;
                }
                if !self.instance.is_null() {
                    vkDestroyInstance(self.instance, std::ptr::null());
                    self.instance = NULL;
                }
                self.window = None;
            }
        }
    }

    impl Drop for Renderer {
        fn drop(&mut self) {
            // SAFETY: dropping happens on the render thread or not at
            // all: the thread owns the only reference. A panic on that
            // thread unwinds through here, so cleanup still runs.
            unsafe { self.destroy() }
        }
    }

    const WAIT_NS: u64 = 1_000_000_000;

    enum Command {
        Set {
            on: bool,
            token: u64,
            session: u64,
            reply: std::sync::mpsc::SyncSender<bool>,
        },
        Window {
            window: NativeWindow,
            width: u32,
            height: u32,
            session: u64,
        },
        Resize {
            width: u32,
            height: u32,
            session: u64,
        },
        Gone {
            session: u64,
            ack: std::sync::mpsc::SyncSender<()>,
        },
    }

    type SharedSender = std::sync::mpsc::Sender<Command>;

    static SLOT: Mutex<Option<(u64, SharedSender)>> = Mutex::new(None);
    static GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    pub(crate) static RUNNING: std::sync::atomic::AtomicBool =
        std::sync::atomic::AtomicBool::new(false);

    fn slot() -> &'static Mutex<Option<(u64, SharedSender)>> {
        &SLOT
    }

    fn current_sender() -> Option<SharedSender> {
        slot()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .map(|(_, tx)| tx.clone())
    }

    /// Starts the render thread if none runs. Serialized with shutdown
    /// by the slot lock: at most one spawn, and a dying thread clears
    /// the slot only if it is still its own generation.
    fn ensure(surface: &'static Surface) -> Option<SharedSender> {
        let mut slot = slot()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((_, tx)) = slot.as_ref() {
            return Some(tx.clone());
        }
        let generation = GEN.fetch_add(1, Ordering::SeqCst) + 1;
        let (tx, rx) = std::sync::mpsc::channel();
        match std::thread::Builder::new()
            .name("agentica-vulkan".into())
            .spawn(move || run(surface, rx, generation))
        {
            Ok(_) => {
                *slot = Some((generation, tx.clone()));
                Some(tx)
            }
            Err(_) => None,
        }
    }

    /// Sends on a cloned handle; the slot lock is never held across a
    /// send, and the channel is unbounded, so UI and VM threads cannot
    /// block here. `false` means no renderer owns the command (a window
    /// carried by a failed send is released with the command, unused).
    fn send(command: Command) -> bool {
        match current_sender() {
            Some(tx) => tx.send(command).is_ok(),
            None => false,
        }
    }

    fn session_now() -> u64 {
        SESSION.load(Ordering::SeqCst)
    }

    pub(super) fn set_enabled(on: bool) -> bool {
        let token = super::next_set_token();
        if !on {
            ACTIVE.store(false, Ordering::SeqCst);
            let (tx, rx) = std::sync::mpsc::sync_channel(1);
            if send(Command::Set {
                on: false,
                token,
                session: session_now(),
                reply: tx,
            }) {
                let _ = rx.recv_timeout(Duration::from_secs(1));
            }
            return false;
        }
        let Some(tx) = current_sender() else {
            return false;
        };
        let (reply_tx, reply_rx) = std::sync::mpsc::sync_channel(1);
        if tx
            .send(Command::Set {
                on: true,
                token,
                session: session_now(),
                reply: reply_tx,
            })
            .is_err()
        {
            return false;
        }
        match reply_rx.recv_timeout(Duration::from_secs(3)) {
            Ok(ok) => ok,
            Err(_) => {
                // Timed out: cancel. Bumping the token makes the late
                // answer stale, and the queued off turns a renderer
                // that is still initializing back off.
                super::next_set_token();
                ACTIVE.store(false, Ordering::SeqCst);
                let (discard, _) = std::sync::mpsc::sync_channel(1);
                send(Command::Set {
                    on: false,
                    token: super::next_set_token(),
                    session: session_now(),
                    reply: discard,
                });
                false
            }
        }
    }

    /// Hands the window to the renderer (spawning it if needed). The
    /// channel is unbounded and ordered, so this neither blocks the UI
    /// thread nor needs an ack; resize and gone commands queue after it.
    pub(crate) fn set_window(
        window: NativeWindow,
        width: u32,
        height: u32,
        surface: &'static Surface,
    ) -> bool {
        let Some(tx) = ensure(surface) else {
            return false;
        };
        tx.send(Command::Window {
            window,
            width,
            height,
            session: session_now(),
        })
        .is_ok()
    }

    pub(crate) fn resize(width: u32, height: u32) {
        send(Command::Resize {
            width,
            height,
            session: session_now(),
        });
    }

    /// Bounded wait for the teardown ack. On a timeout nothing is
    /// released here: the window belongs to the renderer, which
    /// releases it when its teardown finishes.
    pub(crate) fn gone() {
        clear_hud();
        ACTIVE.store(false, Ordering::SeqCst);
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        if send(Command::Gone {
            session: session_now(),
            ack: tx,
        }) {
            let _ = rx.recv_timeout(Duration::from_secs(2));
        }
    }

    fn fallback(renderer: &mut Renderer, reason: &str) {
        // SAFETY: the render thread owns these handles.
        unsafe {
            // The swapchain goes first: its teardown waits for the
            // device, so no fence or semaphore can still be pending
            // when the sync objects are destroyed below.
            renderer.drop_swapchain();
            renderer.drop_sync();
            renderer.drop_scene_buffers();
        }
        renderer.want(false);
        ACTIVE.store(false, Ordering::SeqCst);
        clear_hud();
        renderer.log(&format!("vulkan: {reason}; Canvas fallback"));
    }

    // SAFETY: `renderer` is owned by the render thread calling this.
    unsafe fn prepare(renderer: &mut Renderer) -> bool {
        // SAFETY: as the callers state.
        unsafe {
            if renderer.swapchain.is_some() {
                return true;
            }
            if renderer.window.is_none() {
                // No window to present on yet: unready, so the caller
                // keeps the Java painter instead of parking presents.
                return false;
            }
            if !renderer.make_frame() {
                renderer.log("vulkan: command or vertex setup failed");
                return false;
            }
            if !renderer.make_swapchain() {
                renderer.log("vulkan: swapchain setup failed");
                return false;
            }
            true
        }
    }

    // SAFETY: `renderer` is owned by the render thread calling this.
    unsafe fn recreate(renderer: &mut Renderer) -> bool {
        // SAFETY: as the callers state.
        unsafe {
            // As in `fallback`: idle and drop the swapchain before the
            // sync objects, so nothing pending is destroyed under it.
            renderer.drop_swapchain();
            renderer.drop_sync();
            prepare(renderer)
        }
    }

    fn apply_resize(renderer: &mut Option<Renderer>, width: u32, height: u32) {
        let Some(renderer) = renderer.as_mut() else {
            return;
        };
        renderer.extent = Extent2d { width, height };
        if renderer.swapchain.is_some() {
            // SAFETY: the render thread reads its window.
            let ready = unsafe { recreate(renderer) };
            if !ready {
                fallback(renderer, "no new swapchain");
            } else {
                if renderer.wanted {
                    clear_hud();
                }
                ACTIVE.store(renderer.wanted, Ordering::SeqCst);
            }
        }
    }

    fn handle(
        renderer: &mut Option<Renderer>,
        command: Command,
        session: &mut u64,
        resize: &mut Option<(u32, u32)>,
    ) {
        let stamp = match &command {
            Command::Set { session, .. }
            | Command::Window { session, .. }
            | Command::Resize { session, .. }
            | Command::Gone { session, .. } => *session,
        };
        if stamp < *session {
            // A command of a dead run: answer it, change nothing.
            match command {
                Command::Set { reply, .. } => {
                    let _ = reply.send(false);
                }
                Command::Gone { ack, .. } => {
                    let _ = ack.send(());
                }
                // Window and resize handles drop unused with the command.
                _ => {}
            }
            return;
        }
        *session = stamp;
        match command {
            Command::Set {
                on, token, reply, ..
            } => {
                // A stale token (timed out or superseded) never
                // activates, whenever its answer would have come.
                let ok = match renderer.as_mut() {
                    Some(renderer) if super::set_token_current(token) => {
                        if on {
                            // SAFETY: the render thread reads its window.
                            let ready = unsafe { prepare(renderer) };
                            if ready && super::set_token_current(token) {
                                renderer.want(true);
                                renderer.announced = false;
                                clear_hud();
                                ACTIVE.store(true, Ordering::SeqCst);
                                true
                            } else {
                                renderer.want(false);
                                ACTIVE.store(false, Ordering::SeqCst);
                                false
                            }
                        } else {
                            renderer.want(false);
                            ACTIVE.store(false, Ordering::SeqCst);
                            false
                        }
                    }
                    _ => false,
                };
                let _ = reply.send(ok);
            }
            Command::Window {
                window,
                width,
                height,
                ..
            } => {
                if let Some(renderer) = renderer.as_mut() {
                    // SAFETY: the render thread reads its window.
                    unsafe { renderer.drop_swapchain() };
                    let old = renderer.window.take();
                    renderer.window = Some(window);
                    drop(old);
                    renderer.extent = Extent2d { width, height };
                    renderer.announced = false;
                    if renderer.wanted {
                        // SAFETY: as above.
                        let ready = unsafe { prepare(renderer) };
                        if ready {
                            clear_hud();
                            ACTIVE.store(true, Ordering::SeqCst);
                        } else {
                            renderer.want(false);
                            ACTIVE.store(false, Ordering::SeqCst);
                        }
                    }
                }
            }
            Command::Resize { width, height, .. } => {
                // Coalesced by the drain: only the latest applies.
                *resize = Some((width, height));
            }
            Command::Gone { ack, .. } => {
                clear_hud();
                ACTIVE.store(false, Ordering::SeqCst);
                if let Some(renderer) = renderer.as_mut() {
                    // SAFETY: waits idle before destroying.
                    unsafe { renderer.drop_swapchain() };
                    // Released only now, after the teardown above.
                    drop(renderer.window.take());
                }
                let _ = ack.send(());
            }
        }
    }

    fn run(surface: &'static Surface, commands: Receiver<Command>, generation: u64) {
        RUNNING.store(true, Ordering::SeqCst);
        let mut session = session_now();
        let mut renderer = Renderer::new();
        if renderer.is_none() {
            crate::jni::log_line("vulkan: no instance or device; Canvas fallback");
        }
        'outer: loop {
            if session_now() != session {
                break 'outer;
            }
            let ready = renderer
                .as_ref()
                .is_some_and(|r| r.wanted && r.swapchain.is_some());
            let mut resize: Option<(u32, u32)> = None;
            let mut batch = 0usize;
            let mut first = true;
            loop {
                let message: Option<Command> = if first && !ready {
                    commands.recv_timeout(Duration::from_millis(2)).ok()
                } else {
                    commands.try_recv().ok()
                };
                first = false;
                let Some(command) = message else { break };
                handle(&mut renderer, command, &mut session, &mut resize);
                batch += 1;
                if batch >= 128 {
                    break;
                }
            }
            if let Some((width, height)) = resize {
                apply_resize(&mut renderer, width, height);
            }
            if session_now() != session {
                break 'outer;
            }
            let ready = renderer
                .as_ref()
                .is_some_and(|r| r.wanted && r.swapchain.is_some());
            if !ready {
                continue 'outer;
            }
            // Look before taking: a frame this backend refuses
            // stays in the surface, the mode turns off, and the
            // Java painter takes it next.
            let Some(frame) = surface.peek() else {
                if surface.ended() {
                    break 'outer;
                }
                std::thread::sleep(Duration::from_millis(1));
                continue 'outer;
            };
            {
                if session_now() != session {
                    break 'outer;
                }
                let Some(renderer) = renderer.as_mut() else {
                    continue 'outer;
                };
                let (w, h) = surface.size();
                if !(w > 0.0 && h > 0.0 && w.is_finite() && h.is_finite()) {
                    std::thread::sleep(Duration::from_millis(1));
                    continue 'outer;
                }
                let batch = crate::gpu::decode(&frame, [w, h]);
                if let Some(refused) = batch.unsupported {
                    fallback(renderer, &format!("frame refused ({refused:?})"));
                    continue 'outer;
                }
                // SAFETY: textures upload on this thread, between
                // frames; a failure falls back untaken, as above.
                if let Err(reason) = unsafe { renderer.ensure_textures(&batch, &frame.images) } {
                    fallback(renderer, reason);
                    continue 'outer;
                }
                // SAFETY: as above. Also in a program that goes on in 2D.
                unsafe { renderer.drop_dead_meshes() };
                if let Some(scene) = &frame.scene
                    // SAFETY: as above.
                    && let Err(reason) = unsafe { renderer.prepare_scene(scene) }
                {
                    fallback(renderer, reason);
                    continue 'outer;
                }
                if session_now() != session {
                    break 'outer;
                }
                // Still the frame decoded? A new run or a failure may
                // have replaced it while texturing: look again.
                if surface.take_matching(&frame).is_none() {
                    continue 'outer;
                }
                // SAFETY: the render thread drew the last frame; the
                // fence inside guards reuse.
                let outcome = unsafe { renderer.draw(&batch, frame.scene.as_ref()) };
                use super::DrawOutcome::{Fallback, Presented, PresentedRecreate, Recreate, Skip};
                match outcome {
                    Presented => {
                        set_hud(&batch.texts, session);
                        if !renderer.announced {
                            renderer.announced = true;
                            renderer.log("vulkan: presenting Canvas (FIFO)");
                        }
                    }
                    PresentedRecreate => {
                        if !renderer.announced {
                            renderer.announced = true;
                            renderer.log("vulkan: presenting Canvas (FIFO)");
                        }
                        // SAFETY: as above; rebuilt once, a failure
                        // here is a fallback, never a retry loop.
                        let ready = unsafe { recreate(renderer) };
                        if !ready {
                            fallback(renderer, "no new swapchain");
                        } else {
                            // Activation again: no text of the old
                            // swapchain, then this frame's own.
                            clear_hud();
                            set_hud(&batch.texts, session);
                        }
                    }
                    Skip => {}
                    Recreate => {
                        // SAFETY: as above.
                        let ready = unsafe { recreate(renderer) };
                        if !ready {
                            fallback(renderer, "no new swapchain");
                        } else if renderer.wanted {
                            clear_hud();
                        }
                    }
                    Fallback => fallback(renderer, "a frame failed to draw"),
                }
            }
        }
        // Dropping the renderer destroys the swapchain, then releases
        // the window; dropping the receiver releases any window still
        // queued in a command. Both happen exactly once, here.
        drop(renderer);
        drop(commands);
        {
            let mut slot = slot()
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if slot
                .as_ref()
                .is_some_and(|(stored, _)| *stored == generation)
            {
                *slot = None;
            }
        }
        RUNNING.store(false, Ordering::SeqCst);
        if session_now() == session {
            ACTIVE.store(false, Ordering::SeqCst);
            WANTED.store(false, Ordering::SeqCst);
            clear_hud();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        DrawOutcome, MOST_HELD, active, classify_acquire, classify_present, current_session, holds,
        reset, set_enabled,
    };

    #[test]
    fn hud_payload_rows() {
        use super::HudText;
        let text = |body: &str| HudText {
            x: 44.0,
            y: 39.0,
            size: 20.0,
            anchor: 0.0,
            color: 0xFFFFFFFF,
            text: body.to_string(),
        };
        let big = "b".repeat(super::HUD_BYTES);
        let rows: Vec<(&str, Vec<HudText>, String)> = vec![
            (
                "one line per text",
                vec![text("Balls (Vulkan)")],
                "44 39 20 0 -1 Balls (Vulkan)\n".to_string(),
            ),
            (
                "newline and CR become spaces",
                vec![text("a\nb\rc")],
                "44 39 20 0 -1 a b c\n".to_string(),
            ),
            (
                "over-budget line dropped whole, and all after it",
                vec![text("hi"), text(&big), text("later")],
                "44 39 20 0 -1 hi\n".to_string(),
            ),
            (
                "first line over budget: empty",
                vec![text(&big)],
                String::new(),
            ),
        ];
        let session = current_session();
        for (name, texts, want) in rows {
            super::reset_hud(session);
            super::set_hud(&texts, session);
            assert_eq!(super::lock_hud().1, want, "{name}");
        }
        // A draw that finished across a reset (stale session) writes nothing.
        super::reset_hud(session);
        super::set_hud(&[text("stale")], session + 1);
        assert!(super::lock_hud().1.is_empty());
        super::clear_hud();
        assert!(super::lock_hud().1.is_empty());
    }

    #[test]
    fn results_classify() {
        use DrawOutcome::{Fallback, Presented, PresentedRecreate, Recreate, Skip};
        // VkResult: 0 ok, 1 not ready, 2 timeout, 1000001003 suboptimal,
        // -1000001004 out of date; anything else is a fallback.
        assert_eq!(classify_acquire(0), Presented);
        assert_eq!(classify_acquire(1), Skip);
        assert_eq!(classify_acquire(2), Skip);
        assert_eq!(classify_acquire(1000001003), PresentedRecreate);
        assert_eq!(classify_acquire(-1000001004), Recreate);
        assert_eq!(classify_acquire(-3), Fallback);
        assert_eq!(classify_present(0, false), Presented);
        assert_eq!(classify_present(0, true), PresentedRecreate);
        assert_eq!(classify_present(1000001003, false), PresentedRecreate);
        assert_eq!(classify_present(-1000001004, false), Recreate);
        assert_eq!(classify_present(-1000000000, false), Fallback);
    }

    #[test]
    fn texture_components_are_identity_per_channel() {
        // VkComponentSwizzle: IDENTITY=0, ZERO=1, ONE=2, R=3, G=4,
        // B=5, A=6. [0, 1, 2, 3] would sample G as 0 and B as 1.0
        // (found on the emulator: every sampled texel magenta-
        // shifted while vertex colors and the clear were exact).
        assert_eq!(super::TEXTURE_COMPONENTS, [0, 0, 0, 0]);
    }

    #[test]
    fn shaders_are_spirv_of_the_right_shape() {
        // Drift guard: what the pipeline feeds the driver must stay
        // SPIR-V words, whatever glslc the recipe ran.
        for bytes in [
            include_bytes!("../shaders/canvas_vert.spv") as &[u8],
            include_bytes!("../shaders/canvas_frag.spv"),
            include_bytes!("../shaders/scene_vert.spv"),
            include_bytes!("../shaders/scene_frag.spv"),
        ] {
            assert!(bytes.len() > 100);
            assert_eq!(bytes.len() % 4, 0);
            assert_eq!(
                u32::from_le_bytes(bytes[0..4].try_into().unwrap()),
                0x07230203
            );
        }
    }

    #[test]
    fn format_choice_prefers_unorm_srgb() {
        use super::{USAGE_COLOR_ATTACHMENT, USAGE_VERTEX_BUFFER, choose_format};
        // (format, color space); color space 0 is SRGB_NONLINEAR.
        assert_eq!(choose_format(&[(50, 0), (44, 0)]), Some((44, 0)));
        assert_eq!(choose_format(&[(43, 0), (37, 0)]), Some((37, 0)));
        // *_SRGB formats are never chosen: alone or together they
        // return None, and the caller keeps the Canvas painter.
        assert_eq!(choose_format(&[(50, 0)]), None);
        assert_eq!(choose_format(&[(43, 0), (50, 0)]), None);
        // The pair must match: 44 in another color space is not a pick.
        assert_eq!(choose_format(&[(44, 1), (50, 0)]), None);
        // A lone UNDEFINED is a wildcard, never shadowed by a search.
        assert_eq!(choose_format(&[(0, 0)]), Some((44, 0)));
        assert_eq!(choose_format(&[]), None);
        assert_eq!(USAGE_COLOR_ATTACHMENT, 0x10);
        assert_eq!(USAGE_VERTEX_BUFFER, 0x80);
    }

    #[test]
    fn a_stale_set_token_never_activates() {
        use super::{next_set_token, set_token_current};
        let issued = next_set_token();
        assert!(set_token_current(issued));
        // A timeout (or a later call) bumps the token: the late
        // completion of the issued request is stale and dropped.
        let _cancel = next_set_token();
        assert!(!set_token_current(issued));
    }

    #[test]
    fn a_frame_with_meshes_waits_for_a_window_but_not_for_ever() {
        for (wanted, has_scene, held, want) in [
            (true, true, 0, true),
            (true, true, MOST_HELD - 1, true),
            (true, true, MOST_HELD, false),
            (true, false, 0, false),
            (false, true, 0, false),
        ] {
            let got = holds(wanted, has_scene, held);
            assert_eq!(got, want, "{wanted} {has_scene} {held}");
        }
    }

    #[test]
    fn the_host_opt_in_is_the_fallback() {
        assert!(!set_enabled(true));
        assert!(!set_enabled(false));
        assert!(!active());
    }

    #[test]
    fn a_reset_starts_a_new_run_and_deactivates() {
        let before = current_session();
        reset();
        assert!(current_session() > before);
        assert!(!active());
    }
}
