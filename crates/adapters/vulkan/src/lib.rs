//! Vulkan Canvas backend: the program's `Canvas` words on a
//! `SurfaceView`, behind the `AndroidCanvas.vulkan(true)` opt-in, and the
//! host module `Scene` (`scene`), with its `mesh` format and the arithmetic of
//! `space`.
//!
//! Decision (card #1946, kept): hand FFI to the NDK `libvulkan.so`,
//! no new dependency (`ash` was rejected for one swapchain).
//! `unsafe` lives only in `renderer`, here and in its folder.
//!
//! What is of the app around it comes with the window (`gpu_window`): the
//! `Window` itself, the `Frames` to draw, and the calls of `App`.
//!
//! `gpu.rs` decodes a frame's words into one batch of quads, one for
//! each shape, sprite and text. Java writes the letters (`letters.rs`),
//! each new text once. A frame this backend refuses (a tree, an
//! unknown or truncated word, a crossed polygon, a sprite whose
//! image is not held) is never taken: it is left to the Java painter,
//! that one alone, and the next one is drawn here again.
//! Anything failing at runtime — no Vulkan, no graphics+present
//! queue family, no usable format — turns the mode off, so the Java
//! painter is always the fallback. A lost surface or device, a late
//! frame and a lack of memory get one more try first (`recovery.rs`).
//!
//! The meshes of `Scene` are drawn first, under all of that, by
//! `renderer/scene.rs`: only a frame that has some pays for them.
//!
//! One physical device, its first graphics queue family (present
//! support rechecked against the surface). One frame in flight, or
//! two when one takes almost a refresh (`Pace`, `renderer/flight.rs`):
//! a fence is waited before the command and vertex buffers are reused,
//! and the device before a cached texture is evicted. The renderer takes
//! a frame only after it decoded and textured it, one at a time; until then
//! it fills the one place of the surface, so a program that draws
//! faster waits in its next `present`.

#![deny(unsafe_code)]

mod mesh;
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
mod recovery;
pub mod scene;
mod space;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use micro_canvas::{canvas, frame, gpu, letters};

#[cfg_attr(not(target_os = "android"), allow(unused_imports))]
pub(crate) use crate::gpu::{Batch, Quad};
use crate::letters::Pen;
use crate::scene::Frame;

/// Where the frames of the program are, and what the renderer says of them.
/// One waits at a time, and the painter of the app draws those that the
/// renderer refuses.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub trait Frames: Sync {
    /// The sides that the program sees.
    fn size(&self) -> (f32, f32);
    /// The frame that waits, which stays there. None after `refuse`.
    fn peek(&self) -> Option<Arc<Frame>>;
    /// Takes the frame of `peek`, unless another one is in its place.
    fn take_matching(&self, frame: &Arc<Frame>) -> Option<Arc<Frame>>;
    /// Leaves the frame of `peek` to the painter of the app, that one alone.
    fn refuse(&self, frame: &Arc<Frame>);
    /// Leaves the last frame to be taken once more, unless another one waits.
    fn show_again(&self);
    /// Whether the program is over and its last frame was taken.
    fn ended(&self) -> bool;
    /// The renderer has presented a frame.
    fn presented(&self);
    /// Blocks until the user saw the frame before the next one, if one of the
    /// two is of the painter of the app. `limit` is for a frame that is painted
    /// and not seen yet: a painter still at work may take longer, by a limit of
    /// its own. It has to end once the window leaves.
    fn wait_front(&self, limit: Duration);
    /// Whether the last frames on the screen were all of the renderer.
    fn only_vulkan(&self) -> bool;
}

/// What the renderer asks of the app, on its own thread.
#[derive(Clone, Copy)]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub struct App {
    pub log: fn(&str),
    /// Asked for once, when the thread starts, and dropped as it ends. With
    /// none, a frame with a text is refused.
    pub pen: fn() -> Option<Box<dyn Pen>>,
    /// The calls that fail in a test build, in the form of `renderer/fault.rs`.
    #[cfg(feature = "faults")]
    pub faults: fn() -> String,
}

/// The tests of `scene` count the heap of a program.
#[cfg(test)]
#[global_allocator]
static ALLOCATOR: micro_hosted::heap::ThreadCounting = micro_hosted::heap::ThreadCounting;

/// The run the frames belong to: bumped by `reset` before the program
/// of a new run starts, so a renderer of an old run can never take its
/// frames, even if a command of theirs is still queued or timed out.
static SESSION: AtomicU64 = AtomicU64::new(0);

/// Every `AndroidCanvas.vulkan` call takes the next token. A timed-out or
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

/// Whether a second frame may be in flight. It keeps a program at each refresh
/// when its frames take almost all of one, but they then wait longer for the
/// screen. Each change of mind makes a step of the program too short or too
/// long, so it takes several frames to go on and many to go back.
#[derive(Debug)]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) struct Pace {
    two: bool,
    /// How many of the last frames in a row spoke for the other way.
    against: u32,
    /// The mean of what share of the time from one frame to the next is work,
    /// here and in the GPU.
    share: f32,
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
impl Pace {
    /// Over this share a second frame helps, and under the other one is enough.
    const FULL: f32 = 0.88;
    const LIGHT: f32 = 0.8;

    pub(crate) const fn new() -> Self {
        Self {
            two: false,
            against: 0,
            share: 0.0,
        }
    }

    /// Says it for the frame just presented, of so much work and so long after
    /// the one before, in milliseconds.
    pub(crate) fn second(&mut self, work: f32, step: f32) -> bool {
        // At most the whole step, or one long frame would stand for many.
        self.share += ((work / step.max(0.1)).min(1.0) - self.share) / 16.0;
        let (against, enough) = if self.two {
            (self.share < Self::LIGHT, 60)
        } else {
            (self.share > Self::FULL, 8)
        };
        self.against = if against { self.against + 1 } else { 0 };
        if self.against == enough {
            self.two = !self.two;
            self.against = 0;
        }
        self.two
    }
}

/// The steps of a clock of so many bits between two times. `None` when the
/// second one is not after the first.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn ticks([from, to]: [u64; 2], bits: u32) -> Option<u64> {
    let unused = 64 - bits.clamp(1, 64);
    let ticks = (to.wrapping_sub(from) << unused) >> unused;
    // The clock goes around in minutes at least, so half of that is no frame.
    (ticks < 1 << (63 - unused)).then_some(ticks)
}

/// How one draw ended, classified where the result is read so the
/// policy can be tested without a device.
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) enum DrawOutcome {
    /// Presented. The GPU may still draw it.
    Presented,
    /// Presented, but the swapchain should be rebuilt next frame.
    PresentedRecreate,
    /// Nothing was acquired or submitted: try again next frame.
    Skip,
    /// The swapchain is gone: rebuild swapchain and sync objects.
    Recreate,
    /// Anything else: `recover` tries once more, or the Java painter goes on.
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

/// Turns the GPU path on or off at the program's request (`AndroidCanvas.vulkan`).
/// `true` is answered only once a renderer runs and its probe passed; a
/// failure later is silent and the Java painter resumes by itself. This
/// never spawns the renderer: the window that arrives from JNI does
/// (the `Frames` come with it), so with no window yet the
/// answer is `false` and the caller keeps the Java painter.
pub fn set_enabled(on: bool) -> bool {
    if !on {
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

/// The current run number, for tests.
#[cfg(test)]
fn current_session() -> u64 {
    SESSION.load(Ordering::SeqCst)
}

#[cfg(target_os = "android")]
pub use renderer::Window;

/// A surface window arrived in pixels; ownership moves to the renderer.
/// `false` means it was never queued (the handle is then released at
/// once, unused). While the render thread runs, the `surface` and the `app`
/// of its first window stay.
#[cfg(target_os = "android")]
pub fn gpu_window(
    window: Box<dyn Window>,
    width: u32,
    height: u32,
    surface: &'static dyn Frames,
    app: App,
) -> bool {
    renderer::set_window(window, width, height, surface, app)
}

/// The surface window changed size in pixels. Never blocks the caller;
/// the renderer coalesces a burst to the latest size.
#[cfg(target_os = "android")]
pub fn gpu_resize(width: u32, height: u32) {
    renderer::resize(width, height);
}

/// The surface window went away. Waits a bounded time for the ack; the
/// window stays the renderer's either way and is released there after
/// teardown, never here on a timeout.
#[cfg(target_os = "android")]
pub fn gpu_gone() {
    renderer::gone();
}

/// A new run in this process starts with the Java painter. Called from
/// `Native.begin` before its program starts, so no frame of the new
/// run can be taken by the old renderer. The old renderer
/// exits and releases its window; the next run presents only when a
/// fresh `Gpu` surface is handed over again (a new activity does).
pub fn reset() {
    SESSION.fetch_add(1, Ordering::SeqCst);
    ACTIVE.store(false, Ordering::SeqCst);
    WANTED.store(false, Ordering::SeqCst);
}

/// Whether the render thread is alive to take frames.
pub fn alive() -> bool {
    #[cfg(target_os = "android")]
    {
        renderer::RUNNING.load(Ordering::Relaxed)
    }
    #[cfg(not(target_os = "android"))]
    {
        false
    }
}

#[cfg(any(target_os = "android", test))]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
#[allow(unsafe_code)]
mod renderer {
    #[cfg(test)]
    mod declarations;
    mod fault;
    mod flight;
    mod letters;
    mod scene;

    use super::recovery::{Cause, Recovery, Step};
    use super::{
        ACTIVE, App, Batch, DrawOutcome, Frames, Pace, Quad, SESSION, WANTED, classify_acquire,
        classify_present, ticks,
    };
    use crate::gpu::{
        Area, MAX_TEXTURES, Part, Refused, TextureCache, TextureKey, Turn, Unsupported,
    };
    use crate::letters::{Letters, Unwritten};
    use crate::scene::{Drawn, Frame};
    use fault::{Fault, called, explained, failed, missing};
    use flight::Flight;
    use micro_canvas::image::Image;
    use std::cell::Cell;
    use std::collections::BTreeMap;
    use std::ffi::c_void;
    use std::sync::atomic::Ordering;
    use std::sync::mpsc::Receiver;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    type Handle = *mut c_void;
    type Result = i32;
    const OK: Result = 0;
    const INCOMPLETE: Result = 5;
    const FIFO: i32 = 2;
    // VkShaderStageFlagBits (pinned NDK vulkan_core.h): the fragment
    // bit is 0x10; 0x2 is tessellation control, not fragment.
    const STAGE_VERTEX: i32 = 0x1;
    const STAGE_FRAGMENT: i32 = 0x10;
    const NULL: *mut c_void = std::ptr::null_mut();
    // VkFormat.
    const FLOATS_4: i32 = 109;
    const BYTES_4: i32 = 37;
    const TEXTURE_FORMAT: i32 = 44;
    const VULKAN_1_0: u32 = 0x40_0000;
    const GRAPHICS_QUEUE: u32 = 0x1;
    const SAMPLED_FEATURE: u32 = 0x1;
    const VISIBLE_AND_COHERENT: u32 = 0x2 | 0x4;
    const DEVICE_LOCAL: u32 = 0x1;
    const COLOR_ASPECT: u32 = 0x1;
    const DEPTH_ASPECT: u32 = 0x2;

    /// pCode must be 4-byte aligned; a plain &[u8] is not.
    #[repr(align(4))]
    struct Spv<const N: usize>([u8; N]);

    /// A window of the app, which the renderer drops on its thread after its
    /// swapchain is destroyed. Dropping a queued command drops the window
    /// with it, so it is let go exactly once and never by a caller that
    /// merely timed out waiting.
    ///
    /// # Safety
    /// `handle` is the same `ANativeWindow` each time, alive until the drop.
    pub unsafe trait Window: Send {
        fn handle(&self) -> *mut c_void;
    }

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

    /// `VkPhysicalDeviceProperties`, of which only `timestampPeriod` is read.
    #[repr(C, align(8))]
    struct DeviceProperties {
        api: u32,
        driver: u32,
        vendor: u32,
        device: u32,
        kind: i32,
        name: [u8; 256],
        before: [u8; 444],
        /// The nanoseconds of a step of the clock of the GPU.
        tick: f32,
        after: [u8; 100],
    }

    #[repr(C)]
    struct QueryPoolCreateInfo {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        kind: i32,
        count: u32,
        statistics: u32,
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
        subresource_range: SubresourceRange,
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
    struct ShaderModuleCreateInfo {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        code_size: usize,
        code: *const u8,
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
    struct PipelineCacheCreateInfo {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        initial_data_size: usize,
        initial_data: *const c_void,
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

    impl SubresourceRange {
        const fn whole(aspect_mask: u32) -> Self {
            Self {
                aspect_mask,
                base_mip_level: 0,
                level_count: 1,
                base_array_layer: 0,
                layer_count: 1,
            }
        }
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

    #[cfg_attr(target_os = "android", link(name = "vulkan"))]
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
        fn vkGetPhysicalDeviceProperties(device: Handle, properties: *mut DeviceProperties);
        fn vkCreateQueryPool(
            device: Handle,
            info: *const QueryPoolCreateInfo,
            alloc: *const c_void,
            pool: *mut Handle,
        ) -> Result;
        fn vkDestroyQueryPool(device: Handle, pool: Handle, alloc: *const c_void);
        fn vkCmdResetQueryPool(commands: Handle, pool: Handle, first: u32, count: u32);
        fn vkCmdWriteTimestamp(commands: Handle, stage: u32, pool: Handle, query: u32);
        fn vkGetQueryPoolResults(
            device: Handle,
            pool: Handle,
            first: u32,
            count: u32,
            size: usize,
            data: *mut c_void,
            stride: u64,
            flags: u32,
        ) -> Result;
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
        fn vkCreatePipelineCache(
            device: Handle,
            info: *const PipelineCacheCreateInfo,
            alloc: *const c_void,
            cache: *mut Handle,
        ) -> Result;
        fn vkDestroyPipelineCache(device: Handle, cache: Handle, alloc: *const c_void);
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
        canvas: CanvasPipelines,
        format: i32,
        /// What draws meshes into these images, from the first frame with one.
        scene: Option<scene::Target>,
    }

    /// Each pipeline with its layout.
    #[derive(Clone, Copy)]
    struct CanvasPipelines {
        /// For `Part::Whole`.
        whole: (Handle, Handle),
        /// For `Part::Plain` and `Part::Middle`.
        plain: (Handle, Handle),
        rim: (Handle, Handle),
    }

    impl CanvasPipelines {
        fn of(&self, part: Part) -> (Handle, Handle) {
            match part {
                Part::Whole => self.whole,
                Part::Plain | Part::Middle => self.plain,
                Part::Rim => self.rim,
            }
        }

        fn all(&self) -> [(Handle, Handle); 3] {
            [self.whole, self.plain, self.rim]
        }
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

    /// Why a frame cannot be drawn.
    enum Trouble {
        /// The next one may.
        Frame(&'static str),
        Device(&'static str),
    }

    /// One uploaded texture: its image, memory, view and the
    /// descriptor set that samples it. Lives in the cache until
    /// `gpu::TextureCache` names it for eviction.
    struct TextureEntry {
        image: Handle,
        memory: Handle,
        view: Handle,
        set: Handle,
    }

    struct Broken {
        cause: Cause,
        reason: String,
        /// Since `START`, before the wait of the teardown.
        at: Duration,
    }

    struct Renderer {
        app: App,
        instance: Handle,
        device: Handle,
        physical: Handle,
        family: u32,
        queue: Handle,
        /// Null when the device gave none. Each swapchain makes its pipelines
        /// again, and with it only the first of each kind waits for the
        /// compiler.
        pipelines: Handle,
        extensions: Extensions,
        window: Option<Box<dyn Window>>,
        extent: Extent2d,
        wanted: bool,
        announced: bool,
        /// Nothing is drawn until `recover` has made it good.
        broken: Option<Broken>,
        /// The log has it.
        lost: Cell<bool>,
        /// It was given up for what may pass, so the next window turns it on.
        waits_for_window: bool,
        /// What the log has once: why frames were left to Java, and the like.
        said: Vec<String>,
        swapchain: Option<Box<Swapchain>>,
        pool: Handle,
        /// The frame to draw next, and the last one, which the GPU may still
        /// read.
        now: Flight,
        before: Flight,
        pace: Pace,
        submitted: Instant,
        /// What the frame took to decode. With the recording and the time of
        /// the GPU it is the work that `Pace` sees: not the textures, the
        /// submit and the present, so where a refresh is short a program at the
        /// limit may stay at one frame.
        decoded: Duration,
        /// The milliseconds of the GPU for a frame, as last read: 0 with no clock.
        gpu: f32,
        frames: u32,
        /// The milliseconds of a step of the clock of the GPU, and the bits of
        /// it that count: none when it has no clock.
        tick: f32,
        clock_bits: u32,
        upload_commands: Handle,
        desc_layout: Handle,
        desc_pool: Handle,
        sampler: Handle,
        textures: BTreeMap<TextureKey, TextureEntry>,
        cache: TextureCache,
        white: Option<Box<TextureEntry>>,
        scene: scene::Buffers,
        texts: letters::Texts,
    }

    impl Renderer {
        fn new(app: App) -> Option<Self> {
            // SAFETY: every call below is checked; a failed step drops
            // what was made and the probe answers `false`.
            unsafe {
                let program = ApplicationInfo {
                    s_type: 0,
                    next: std::ptr::null(),
                    name: c"agentica-canvas".as_ptr().cast::<i8>(),
                    version: 0x00400000,
                    engine_name: c"agentica-micro".as_ptr().cast::<i8>(),
                    engine_version: 0x00400000,
                    api_version: VULKAN_1_0,
                };
                let ext_names = [
                    c"VK_KHR_surface".as_ptr().cast::<i8>(),
                    c"VK_KHR_android_surface".as_ptr().cast::<i8>(),
                ];
                let info = InstanceCreateInfo {
                    s_type: 1,
                    next: std::ptr::null(),
                    flags: 0,
                    application_info: &program,
                    enabled_layer_count: 0,
                    layers: std::ptr::null(),
                    enabled_extension_count: ext_names.len() as u32,
                    extensions: ext_names.as_ptr(),
                };
                let mut instance: Handle = NULL;
                if failed!(vkCreateInstance(&info, std::ptr::null(), &mut instance))
                    || instance.is_null()
                {
                    return None;
                }
                let mut found = match Renderer::probe(instance, app) {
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
        unsafe fn probe(instance: Handle, app: App) -> Option<Self> {
            // SAFETY: the probe only reads what the loader enumerates.
            unsafe {
                let ext_device = c"VK_KHR_swapchain";
                let mut count = 0u32;
                if failed!(vkEnumeratePhysicalDevices(
                    instance,
                    &mut count,
                    std::ptr::null_mut()
                )) || fault::lacks(count == 0, "GPU")
                {
                    return None;
                }
                let mut devices = vec![NULL; count as usize];
                if failed!(vkEnumeratePhysicalDevices(
                    instance,
                    &mut count,
                    devices.as_mut_ptr()
                )) {
                    return None;
                }
                let mut chosen: Option<(Handle, u32, u32)> = None;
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
                    let Some((family, bits)) = properties
                        .iter()
                        .enumerate()
                        .find(|(_, q)| q.flags & GRAPHICS_QUEUE != 0 && q.queue_count > 0)
                        .map(|(index, q)| (index as u32, q.timestamp_bits))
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
                    vkGetPhysicalDeviceFormatProperties(
                        physical,
                        TEXTURE_FORMAT,
                        &mut format_properties,
                    );
                    if format_properties.optimal_tiling_features & SAMPLED_FEATURE == 0 {
                        continue;
                    }
                    // A present-capable family needs a surface; without a
                    // window the graphics family is the probe's answer, and
                    // the window step re-checks present support.
                    chosen = Some((physical, family, bits));
                    break;
                }
                let Some((physical, family, clock_bits)) = chosen else {
                    missing("GPU that draws and has the format of the images");
                    return None;
                };
                let mut limits: DeviceProperties = std::mem::zeroed();
                vkGetPhysicalDeviceProperties(physical, &mut limits);
                (app.log)(&fault::gpu(&limits));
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
                if failed!(vkCreateDevice(
                    physical,
                    &device_info,
                    std::ptr::null(),
                    &mut device
                )) || device.is_null()
                {
                    return None;
                }
                let mut queue: Handle = NULL;
                vkGetDeviceQueue(device, family, 0, &mut queue);
                if queue.is_null() {
                    missing("queue");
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
                        missing("function for the swapchain");
                        vkDestroyDevice(device, std::ptr::null());
                        return None;
                    }
                };
                let cache_info = PipelineCacheCreateInfo {
                    s_type: 17,
                    next: std::ptr::null(),
                    flags: 0,
                    initial_data_size: 0,
                    initial_data: std::ptr::null(),
                };
                let mut pipelines: Handle = NULL;
                let none = std::ptr::null();
                if failed!(vkCreatePipelineCache(
                    device,
                    &cache_info,
                    none,
                    &mut pipelines
                )) {
                    (app.log)(&explained("vulkan: no pipeline cache"));
                    pipelines = NULL;
                }
                Some(Self {
                    app,
                    instance: NULL,
                    device,
                    physical,
                    family,
                    queue,
                    pipelines,
                    extensions,
                    window: None,
                    extent: Extent2d {
                        width: 0,
                        height: 0,
                    },
                    wanted: false,
                    announced: false,
                    broken: None,
                    lost: Cell::new(false),
                    waits_for_window: false,
                    said: Vec::new(),
                    swapchain: None,
                    pool: NULL,
                    now: Flight::NONE,
                    before: Flight::NONE,
                    pace: Pace::new(),
                    submitted: Instant::now(),
                    decoded: Duration::ZERO,
                    gpu: 0.0,
                    frames: 0,
                    tick: limits.tick / 1e6,
                    clock_bits,
                    upload_commands: NULL,
                    desc_layout: NULL,
                    desc_pool: NULL,
                    sampler: NULL,
                    textures: BTreeMap::new(),
                    cache: TextureCache::new(),
                    white: None,
                    scene: scene::Buffers::default(),
                    texts: letters::Texts::default(),
                })
            }
        }

        fn want(&mut self, on: bool) {
            self.wanted = on;
            WANTED.store(on, Ordering::SeqCst);
        }

        fn is_ready(&self) -> bool {
            self.wanted && self.broken.is_none() && self.swapchain.is_some()
        }

        /// Leaves the last fault to `recover`, as `what`.
        fn breaks(&mut self, what: &str) {
            let cause = fault::last_cause();
            self.lost.set(self.lost.get() || cause == Cause::Device);
            let reason = explained(what);
            self.broken = Some(Broken {
                cause,
                reason,
                at: START.elapsed(),
            });
        }

        /// A new reason to try: what broke before is as if it broke now, or a
        /// device that was given up would look too recent for ever.
        fn breaks_now(&mut self) {
            if let Some(broken) = &mut self.broken {
                broken.at = START.elapsed();
            }
        }

        fn log(&self, line: &str) {
            (self.app.log)(line);
        }

        fn log_once(&mut self, line: String) {
            if !self.said.contains(&line) {
                self.log(&line);
                self.said.push(line);
            }
        }

        /// Waits for the device before something is destroyed, which goes on
        /// in any case. Whether the device is lost, and then that is the last
        /// fault.
        // SAFETY: called on the render thread, which owns every handle.
        unsafe fn idle(&self) -> bool {
            // SAFETY: as this function.
            let failed = unsafe { failed!(vkDeviceWaitIdle(self.device)) };
            let lost = failed && fault::last_cause() == Cause::Device;
            let known = self.lost.replace(self.lost.get() || lost);
            if failed && !(lost && known) {
                self.log(&format!("vulkan: {}", fault::last()));
            }
            lost
        }

        // SAFETY: called on the render thread, which owns every handle.
        unsafe fn make_swapchain(&mut self) -> bool {
            // SAFETY: the window and device are checked live on this thread.
            unsafe {
                let Some(window) = self.window.as_ref().map(|window| window.handle()) else {
                    return false;
                };
                if self.extent.width == 0 || self.extent.height == 0 {
                    missing("size of the window");
                    return false;
                }
                let surface_info = AndroidSurfaceCreateInfo {
                    s_type: 1000008000,
                    next: std::ptr::null(),
                    flags: 0,
                    window,
                };
                let mut surface: Handle = NULL;
                if failed!(
                    "vkCreateAndroidSurfaceKHR",
                    (self.extensions.create_surface)(
                        self.instance,
                        &surface_info,
                        std::ptr::null(),
                        &mut surface,
                    )
                ) || surface.is_null()
                {
                    return false;
                }
                let mut supported = 0u32;
                if failed!(
                    "vkGetPhysicalDeviceSurfaceSupportKHR",
                    (self.extensions.surface_support)(
                        self.physical,
                        self.family,
                        surface,
                        &mut supported,
                    )
                ) || fault::lacks(supported == 0, "queue that presents")
                {
                    (self.extensions.destroy_surface)(self.instance, surface, std::ptr::null());
                    return false;
                }
                // SAFETY: a zeroed capabilities struct is fully overwritten.
                let mut caps: SurfaceCapabilities = std::mem::zeroed();
                if failed!(
                    "vkGetPhysicalDeviceSurfaceCapabilitiesKHR",
                    (self.extensions.surface_capabilities)(self.physical, surface, &mut caps)
                ) {
                    (self.extensions.destroy_surface)(self.instance, surface, std::ptr::null());
                    return false;
                }
                if caps.supported_usage_flags & super::USAGE_COLOR_ATTACHMENT == 0 {
                    missing("image to draw in");
                    (self.extensions.destroy_surface)(self.instance, surface, std::ptr::null());
                    return false;
                }
                let mut format_count = 0u32;
                if failed!(
                    "vkGetPhysicalDeviceSurfaceFormatsKHR",
                    (self.extensions.surface_formats)(
                        self.physical,
                        surface,
                        &mut format_count,
                        std::ptr::null_mut(),
                    )
                ) || fault::lacks(format_count == 0, "format")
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
                if failed!(
                    "vkGetPhysicalDeviceSurfaceFormatsKHR",
                    (self.extensions.surface_formats)(
                        self.physical,
                        surface,
                        &mut format_count,
                        formats.as_mut_ptr(),
                    )
                ) {
                    (self.extensions.destroy_surface)(self.instance, surface, std::ptr::null());
                    return false;
                }
                // UNORM first, with the SRGB_NONLINEAR color space:
                // see `choose_format`. None means the Canvas fallback.
                let pairs: Vec<(i32, i32)> =
                    formats.iter().map(|f| (f.format, f.color_space)).collect();
                let chosen = super::choose_format(&pairs);
                let Some((format, color_space)) = chosen else {
                    missing("usable format");
                    (self.extensions.destroy_surface)(self.instance, surface, std::ptr::null());
                    return false;
                };
                // VkCompositeAlphaFlagBitsKHR, first supported wins.
                const COMPOSITE_ALPHAS: [u32; 4] = [0x1, 0x2, 0x4, 0x8];
                let composite_alpha = COMPOSITE_ALPHAS
                    .into_iter()
                    .find(|flag| caps.supported_composite_alpha & flag != 0)
                    .unwrap_or(COMPOSITE_ALPHAS[0]);
                let mut modes = 0u32;
                let modes_of = self.extensions.surface_present_modes;
                let none = std::ptr::null_mut();
                let name = "vkGetPhysicalDeviceSurfacePresentModesKHR";
                let mut unread =
                    fault::noted(name, modes_of(self.physical, surface, &mut modes, none));
                let mut present_modes = vec![0i32; modes.max(1) as usize];
                if modes > 0 {
                    let room = present_modes.as_mut_ptr();
                    let result = modes_of(self.physical, surface, &mut modes, room);
                    // FIFO may be among those that it gave.
                    unread |= result != INCOMPLETE && fault::noted(name, result);
                }
                if unread {
                    (self.extensions.destroy_surface)(self.instance, surface, std::ptr::null());
                    return false;
                }
                if modes == 0 || !present_modes.contains(&FIFO) {
                    // FIFO is mandatory in Vulkan; its absence is a no.
                    missing("FIFO");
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
                    missing("size of the surface");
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
                if failed!(
                    "vkCreateSwapchainKHR",
                    (self.extensions.create_swapchain)(
                        self.device,
                        &create,
                        std::ptr::null(),
                        &mut swapchain,
                    )
                ) || swapchain.is_null()
                {
                    (self.extensions.destroy_surface)(self.instance, surface, std::ptr::null());
                    return false;
                }
                let mut image_count = 0u32;
                let uncounted = failed!(
                    "vkGetSwapchainImagesKHR",
                    (self.extensions.get_swapchain_images)(
                        self.device,
                        swapchain,
                        &mut image_count,
                        std::ptr::null_mut(),
                    )
                );
                let mut images = vec![NULL; image_count.max(1) as usize];
                if uncounted
                    || failed!(
                        "vkGetSwapchainImagesKHR",
                        (self.extensions.get_swapchain_images)(
                            self.device,
                            swapchain,
                            &mut image_count,
                            images.as_mut_ptr(),
                        )
                    )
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
                        components: super::TEXTURE_COMPONENTS,
                        subresource_range: SubresourceRange::whole(COLOR_ASPECT),
                    };
                    let mut view: Handle = NULL;
                    if failed!(vkCreateImageView(
                        self.device,
                        &view_info,
                        std::ptr::null(),
                        &mut view
                    )) {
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
                if failed!(vkCreateRenderPass(
                    self.device,
                    &pass_info,
                    std::ptr::null(),
                    &mut render_pass
                )) {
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
                    if failed!(vkCreateFramebuffer(
                        self.device,
                        &fb_info,
                        std::ptr::null(),
                        &mut framebuffer,
                    )) {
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
                let Some(canvas) = self.make_canvas_pipelines(render_pass, None) else {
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
                    if failed!(vkCreateSemaphore(
                        self.device,
                        &semaphore_info,
                        std::ptr::null(),
                        &mut semaphore,
                    )) || semaphore.is_null()
                    {
                        for done in rendered.drain(..) {
                            vkDestroySemaphore(self.device, done, std::ptr::null());
                        }
                        self.destroy_pipelines(&canvas.all());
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
                    canvas,
                    format,
                    scene: None,
                }));
                true
            }
        }

        /// The pipelines of the shapes and sprites, with `depth` for the pass
        /// that has a depth buffer.
        // SAFETY: same contract as `make_swapchain`.
        unsafe fn make_canvas_pipelines(
            &self,
            render_pass: Handle,
            depth: Option<&scene::DepthState>,
        ) -> Option<CanvasPipelines> {
            const VERTEX: Spv<3052> = Spv(*include_bytes!("../shaders/canvas_vert.spv"));
            const LARGE: Spv<4252> = Spv(*include_bytes!("../shaders/large_vert.spv"));
            const FRAGMENT: Spv<2504> = Spv(*include_bytes!("../shaders/canvas_frag.spv"));
            const PLAIN: Spv<444> = Spv(*include_bytes!("../shaders/plain_frag.spv"));
            if self.desc_layout.is_null() {
                return None;
            }
            let attribute = |location, format, offset| VertexAttribute {
                location,
                binding: 0,
                format,
                offset,
            };
            let bindings = [VertexBinding {
                binding: 0,
                stride: Quad::SIZE as u32,
                input_rate: 1,
            }];
            let attributes = [
                attribute(0, FLOATS_4, 0),
                attribute(1, FLOATS_4, 16),
                attribute(2, FLOATS_4, 32),
                attribute(3, BYTES_4, 48),
            ];
            let sets = [self.desc_layout];
            let spec = |name, vertex, fragment| PipelineSpec {
                name,
                vertex,
                fragment,
                bindings: &bindings,
                attributes: &attributes,
                cull_mode: 0,
                depth,
                sets: &sets,
                push_constant_bytes: 0,
            };
            let shaders: [(_, &[u8], &[u8]); 3] = [
                ("canvas", &VERTEX.0, &FRAGMENT.0),
                ("plain", &LARGE.0, &PLAIN.0),
                ("rim", &LARGE.0, &FRAGMENT.0),
            ];
            let mut made = Vec::new();
            for (name, vertex, fragment) in shaders {
                // SAFETY: as this function.
                match unsafe { self.make_pipeline(render_pass, &spec(name, vertex, fragment)) } {
                    Some(pipeline) => made.push(pipeline),
                    None => {
                        // SAFETY: as this function; nothing uses them yet.
                        unsafe { self.destroy_pipelines(&made) };
                        return None;
                    }
                }
            }
            let [whole, plain, rim] = made.try_into().ok()?;
            Some(CanvasPipelines { whole, plain, rim })
        }

        // SAFETY: same contract as `make_swapchain`, with no frame in flight.
        unsafe fn destroy_pipelines(&self, pipelines: &[(Handle, Handle)]) {
            for (pipeline, layout) in pipelines {
                // SAFETY: as this function.
                unsafe {
                    vkDestroyPipeline(self.device, *pipeline, std::ptr::null());
                    vkDestroyPipelineLayout(self.device, *layout, std::ptr::null());
                }
            }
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
                let shader = |bytes: &[u8], stage: &str| -> Option<Handle> {
                    if !bytes.len().is_multiple_of(4) || bytes.is_empty() {
                        return None;
                    }
                    let info = ShaderModuleCreateInfo {
                        s_type: 16,
                        next: std::ptr::null(),
                        flags: 0,
                        code_size: bytes.len(),
                        code: bytes.as_ptr(),
                    };
                    let mut module: Handle = NULL;
                    if failed!(vkCreateShaderModule(
                        self.device,
                        &info as *const ShaderModuleCreateInfo as *const c_void,
                        std::ptr::null(),
                        &mut module,
                    )) || module.is_null()
                    {
                        self.log(&format!("vulkan: {} {stage} shader failed", spec.name));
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
                const VIEWPORT_AND_SCISSOR: [i32; 2] = [0, 1];
                let dynamic = DynamicState {
                    s_type: 27,
                    next: std::ptr::null(),
                    flags: 0,
                    dynamic_count: 2,
                    dynamics: VIEWPORT_AND_SCISSOR.as_ptr(),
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
                if failed!(vkCreatePipelineLayout(
                    self.device,
                    &layout_info,
                    std::ptr::null(),
                    &mut layout,
                )) || layout.is_null()
                {
                    self.log(&format!("vulkan: {} pipeline layout failed", spec.name));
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
                let failed = failed!(vkCreateGraphicsPipelines(
                    self.device,
                    self.pipelines,
                    1,
                    &info,
                    std::ptr::null(),
                    &mut pipeline,
                ));
                fail(self.device, vert, frag);
                if failed || pipeline.is_null() {
                    self.log(&format!("vulkan: {} pipeline failed", spec.name));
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
                    && !self.now.commands.is_null()
                    && !self.upload_commands.is_null()
                    && !self.desc_pool.is_null()
                {
                    return self.make_sync();
                }
                self.drop_sync();
                self.drop_descriptors();
                if !self.pool.is_null() {
                    vkDestroyCommandPool(self.device, self.pool, std::ptr::null());
                    self.pool = NULL;
                    self.now.commands = NULL;
                    self.before.commands = NULL;
                    self.upload_commands = NULL;
                }
                let pool_info = CommandPoolCreateInfo {
                    s_type: 39,
                    next: std::ptr::null(),
                    flags: 0x2,
                    queue_family_index: self.family,
                };
                let mut pool: Handle = NULL;
                if failed!(vkCreateCommandPool(
                    self.device,
                    &pool_info,
                    std::ptr::null(),
                    &mut pool
                )) || pool.is_null()
                {
                    return false;
                }
                if !self.make_commands(pool) {
                    vkDestroyCommandPool(self.device, pool, std::ptr::null());
                    return false;
                }
                self.pool = pool;
                if !self.make_textures() {
                    return false;
                }
                self.make_sync()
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
        // texture of a run with no sprite, in locals first: a failure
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
                if failed!(vkCreateDescriptorSetLayout(
                    self.device,
                    &layout_info,
                    std::ptr::null(),
                    &mut layout,
                )) || layout.is_null()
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
                if failed!(vkCreateSampler(
                    self.device,
                    &sampler_info,
                    std::ptr::null(),
                    &mut sampler
                )) || sampler.is_null()
                {
                    self.drop_descriptors();
                    return false;
                }
                self.sampler = sampler;
                // The textures, the white one and the texts.
                const SETS: u32 = MAX_TEXTURES as u32 + 2;
                // FREE_DESCRIPTOR_SET: an evicted texture releases
                // its set back to the pool.
                let sizes = [DescriptorPoolSize {
                    descriptor_type: 1,
                    descriptor_count: SETS,
                }];
                let pool_info = DescriptorPoolCreateInfo {
                    s_type: 33,
                    next: std::ptr::null(),
                    flags: 0x1,
                    max_sets: SETS,
                    pool_size_count: 1,
                    pool_sizes: sizes.as_ptr(),
                };
                let mut pool: Handle = NULL;
                if failed!(vkCreateDescriptorPool(
                    self.device,
                    &pool_info,
                    std::ptr::null(),
                    &mut pool
                )) || pool.is_null()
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
            // under a pending draw; null fields are skipped. If
            // the wait fails, as on a lost device, the teardown goes on.
            unsafe {
                if self.device.is_null() {
                    return;
                }
                self.idle();
                for entry in std::mem::take(&mut self.textures).into_values() {
                    self.destroy_entry_handles(&entry);
                }
                if let Some(white) = self.white.take() {
                    self.destroy_entry_handles(&white);
                }
                self.drop_texts();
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
        // device idles first (a frame in flight may sample it, and
        // the frame naming it has not been recorded), then its
        // handles die and the pure cache forgets it.
        unsafe fn destroy_texture(&mut self, key: TextureKey) {
            // SAFETY: as above. The eviction goes on if the wait fails.
            unsafe {
                self.idle();
                if let Some(entry) = self.textures.remove(&key) {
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
                if failed!(vkCreateBuffer(
                    device,
                    &buffer_info,
                    std::ptr::null(),
                    &mut staging
                )) || staging.is_null()
                {
                    return None;
                }
                let mut requirements: MemoryRequirements = std::mem::zeroed();
                vkGetBufferMemoryRequirements(device, staging, &mut requirements);
                let Some(host) = self
                    .find_memory(&requirements, VISIBLE_AND_COHERENT)
                    .or_else(|| self.find_memory(&requirements, 0))
                else {
                    missing("type of memory");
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
                if failed!(vkAllocateMemory(
                    device,
                    &mem_info,
                    std::ptr::null(),
                    &mut staging_memory
                )) || staging_memory.is_null()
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
                if failed!(vkBindBufferMemory(device, staging, staging_memory, 0)) {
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
                if failed!(vkMapMemory(
                    device,
                    staging_memory,
                    0,
                    u64::MAX,
                    0,
                    &mut mapped
                )) || mapped.is_null()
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
                    format: TEXTURE_FORMAT,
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
                if failed!(vkCreateImage(
                    device,
                    &image_info,
                    std::ptr::null(),
                    &mut image
                )) || image.is_null()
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
                    .find_memory(&img_requirements, DEVICE_LOCAL)
                    .or_else(|| self.find_memory(&img_requirements, 0))
                else {
                    missing("type of memory");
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
                if failed!(vkAllocateMemory(
                    device,
                    &img_mem_info,
                    std::ptr::null(),
                    &mut memory
                )) || memory.is_null()
                    || failed!(vkBindImageMemory(device, image, memory, 0))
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
                if failed!(vkResetCommandBuffer(commands, 0)) {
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
                if failed!(vkBeginCommandBuffer(commands, &begin)) {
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
                let range = SubresourceRange::whole(COLOR_ASPECT);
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
                        aspect_mask: COLOR_ASPECT,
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
                if failed!(vkEndCommandBuffer(commands)) {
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
                if failed!(vkQueueSubmit(self.queue, 1, &submit, NULL)) {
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
                if failed!(vkDeviceWaitIdle(device)) {
                    // A lost device ended the copy. Else it may still
                    // go on, and what it uses is leaked, not freed.
                    if fault::last_cause() == Cause::Device {
                        fail(
                            image,
                            memory,
                            view,
                            set,
                            staging,
                            staging_memory,
                            self.desc_pool,
                        );
                    }
                    return None;
                }
                let view_info = ImageViewCreateInfo {
                    s_type: 15,
                    next: std::ptr::null(),
                    flags: 0,
                    image,
                    view_type: 1,
                    format: TEXTURE_FORMAT,
                    components: super::TEXTURE_COMPONENTS,
                    subresource_range: SubresourceRange::whole(COLOR_ASPECT),
                };
                if failed!(vkCreateImageView(
                    device,
                    &view_info,
                    std::ptr::null(),
                    &mut view
                )) || view.is_null()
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
                if failed!(vkAllocateDescriptorSets(device, &alloc_info, &mut set)) || set.is_null()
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
        // the caller does not take the frame.
        unsafe fn ensure_textures(
            &mut self,
            batch: &Batch,
            images: &BTreeMap<u32, Arc<Image>>,
        ) -> std::result::Result<(), Trouble> {
            // SAFETY: uploads and evictions are the checked steps
            // above; the image map is the frame's own.
            unsafe {
                let protected = batch.texture_keys();
                // Count first, before any eviction (each idles
                // the device) or upload: a frame sampling more
                // textures than the cache holds is refused whole.
                if protected.len() > MAX_TEXTURES {
                    return Err(Trouble::Frame("more images than the cache holds"));
                }
                if self.white.is_none() && !self.make_textures() {
                    return Err(Trouble::Device("texture setup failed"));
                }
                for key in &protected {
                    // Defensive dedupe: a resident entry is used
                    // as it stands, never uploaded a second time
                    // beside (and orphaning) the first.
                    if self.textures.contains_key(key) {
                        self.cache.touch(*key);
                        continue;
                    }
                    // Heal a bookkeeping slip before planning: a
                    // key the cache holds without handles is a miss.
                    self.cache.remove(*key);
                    let Some(image) = images.get(&key.id) else {
                        return Err(Trouble::Frame("an image is missing"));
                    };
                    let token = image.token();
                    if token != key.token
                        || key.columns != image.columns as u32
                        || key.rows != image.rows() as u32
                    {
                        return Err(Trouble::Frame("an image is another one"));
                    }
                    let bytes = TextureCache::key_bytes(*key);
                    let Some(evict) = self.cache.plan_insert(*key, bytes, &protected) else {
                        return Err(Trouble::Frame("its images do not fit the cache"));
                    };
                    for old in evict {
                        self.destroy_texture(old);
                    }
                    match self.make_texture_entry(*key, &image.pixels) {
                        Some(entry) => {
                            self.textures.insert(*key, entry);
                            self.cache.insert(*key, bytes);
                        }
                        None => return Err(Trouble::Device("an image did not upload")),
                    }
                }
                Ok(())
            }
        }

        /// Room for so many quads. `false` when the device gives none.
        // SAFETY: same contract as `make_swapchain`.
        unsafe fn ensure_quads(&mut self, count: usize) -> bool {
            let old = self.now.quads.take();
            // SAFETY: as this function.
            self.now.quads =
                unsafe { self.grown(old, count * Quad::SIZE, super::USAGE_VERTEX_BUFFER) };
            self.now.quads.is_some()
        }

        // SAFETY: as `ensure_quads`, once the device is idle.
        unsafe fn drop_quads(&mut self) {
            for old in [self.now.quads.take(), self.before.quads.take()] {
                // SAFETY: as this function.
                old.inspect(|old| unsafe { self.destroy_host_buffer(old) });
            }
        }

        /// `may_overlap`: whether the next frame may be made before this one
        /// ends.
        // SAFETY: same contract as `make_swapchain`; `settle` was true and
        // `ensure_quads` made room for `batch`.
        unsafe fn draw(
            &mut self,
            batch: &Batch,
            scene: Option<&Drawn>,
            may_overlap: bool,
        ) -> DrawOutcome {
            // SAFETY: waits are bounded and checked; a failed command
            // path reports Fallback so the caller rebuilds sync objects
            // instead of reusing possibly-signaled semaphores.
            unsafe {
                use super::DrawOutcome::{Fallback, Presented, PresentedRecreate, Recreate, Skip};
                let lacking = |what| {
                    missing(what);
                    Fallback
                };
                if !self.now.is_ready() {
                    return lacking("commands");
                }
                let Some(quads) = self.now.quads.as_ref() else {
                    return lacking("buffer for the shapes");
                };
                let Some(swapchain) = self.swapchain.as_deref() else {
                    return lacking("swapchain");
                };
                let target = match (scene, swapchain.scene.as_ref()) {
                    (None, _) => None,
                    (Some(scene), Some(target)) => Some((scene, target)),
                    (Some(_), None) => return lacking("depth buffer"),
                };
                // Every run's set must be resident before acquiring an
                // image: pure bookkeeping, and a miss here has spent
                // nothing yet. The caller ensured them pre-take; a
                // miss is a bookkeeping slip, so fall back rather
                // than draw with a stale handle.
                let white = match self.white.as_deref() {
                    Some(white) => white.set,
                    None => return lacking("white image"),
                };
                let mut run_sets: Vec<Handle> = Vec::with_capacity(batch.runs.len());
                for run in &batch.runs {
                    let set = match run.texture {
                        None => white,
                        Some(TextureKey::LETTERS) => match self.texts.set() {
                            Some(set) => set,
                            None => return lacking("image of the texts"),
                        },
                        Some(key) => match self.textures.get(&key) {
                            Some(entry) => entry.set,
                            None => return lacking("image of a sprite"),
                        },
                    };
                    run_sets.push(set);
                }
                let mut image = 0u32;
                let result = called!(
                    "vkAcquireNextImageKHR",
                    (self.extensions.acquire_next_image)(
                        self.device,
                        swapchain.handle,
                        WAIT_NS,
                        self.now.image_ready,
                        NULL,
                        &mut image,
                    )
                );
                let acquired = classify_acquire(result);
                if matches!(acquired, Skip | Fallback) {
                    fault::note(Fault::Call("vkAcquireNextImageKHR", result));
                }
                let suboptimal = acquired == PresentedRecreate;
                match acquired {
                    Presented | PresentedRecreate => {}
                    Skip => return Skip,
                    Recreate => return Recreate,
                    Fallback => return Fallback,
                }
                if image as usize >= swapchain.views.len() {
                    return lacking("such image in the swapchain");
                }
                let acquired = Instant::now();
                if let Some(gpu) = self.gpu_time() {
                    self.gpu = gpu;
                }
                std::ptr::copy_nonoverlapping(
                    batch.quads.as_ptr(),
                    quads.mapped.cast::<Quad>(),
                    batch.quads.len(),
                );
                if failed!(vkResetCommandBuffer(self.now.commands, 0)) {
                    return Fallback;
                }
                let begin = CommandBufferBeginInfo {
                    s_type: 42,
                    next: std::ptr::null(),
                    flags: 0,
                    inheritance: std::ptr::null(),
                };
                if failed!(vkBeginCommandBuffer(self.now.commands, &begin)) {
                    return Fallback;
                }
                // To read the clock takes some of the time that it saves. An odd
                // number, as two kinds of frame may take turns.
                self.frames = self.frames.wrapping_add(1);
                let timed = self.frames.is_multiple_of(5) && !self.now.clock.is_null();
                if timed {
                    self.start_clock();
                }
                let copied = self.record_texts(self.now.commands);
                let (render_pass, framebuffer, canvas) = match target {
                    None => (
                        swapchain.render_pass,
                        swapchain.views[image as usize].1,
                        swapchain.canvas,
                    ),
                    Some((_, target)) => match target.pass(image as usize) {
                        Some(pass) => pass,
                        None => return lacking("pipelines for the meshes"),
                    },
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
                vkCmdBeginRenderPass(self.now.commands, &begin_pass, 0);
                let viewport = Viewport {
                    x: 0.0,
                    y: 0.0,
                    width: swapchain.extent.width as f32,
                    height: swapchain.extent.height as f32,
                    min_depth: 0.0,
                    max_depth: 1.0,
                };
                vkCmdSetViewport(self.now.commands, 0, 1, &viewport);
                let scissor = Rect2d {
                    offset: [0, 0],
                    extent: swapchain.extent,
                };
                vkCmdSetScissor(self.now.commands, 0, 1, &scissor);
                if let Some((scene, target)) = target {
                    self.draw_scene(scene, target, swapchain);
                }
                // A change of either has its cost in each tile of the GPU.
                let (mut pipeline, mut set) = (NULL, NULL);
                let mut bound = None;
                for (run, own) in batch.runs.iter().zip(run_sets.iter()) {
                    let (wanted, layout) = canvas.of(run.part);
                    if pipeline != wanted {
                        pipeline = wanted;
                        vkCmdBindPipeline(self.now.commands, 0, pipeline);
                    }
                    if !run.part.plain() && set != *own {
                        set = *own;
                        let none = std::ptr::null();
                        vkCmdBindDescriptorSets(self.now.commands, 0, layout, 0, 1, &set, 0, none);
                    }
                    // Not a first instance: some Metal devices have none.
                    if bound != Some(run.first) {
                        bound = Some(run.first);
                        let offset = u64::from(run.first) * Quad::SIZE as u64;
                        vkCmdBindVertexBuffers(self.now.commands, 0, 1, &quads.handle, &offset);
                    }
                    let (first, vertices) = run.part.vertices();
                    vkCmdDraw(self.now.commands, vertices, run.count, first, 0);
                }
                vkCmdEndRenderPass(self.now.commands);
                if timed {
                    self.stop_clock();
                }
                if failed!(vkEndCommandBuffer(self.now.commands)) {
                    return Fallback;
                }
                let rendered = swapchain.rendered[image as usize];
                let stage = flight::COLOR_OUTPUT;
                let submit = SubmitInfo {
                    s_type: 4,
                    next: std::ptr::null(),
                    wait_count: 1,
                    waits: &self.now.image_ready,
                    wait_stages: &stage,
                    command_count: 1,
                    commands: &self.now.commands,
                    signal_count: 1,
                    signals: &rendered,
                };
                let recorded = acquired.elapsed();
                if failed!(vkResetFences(self.device, 1, &self.now.done)) {
                    return Fallback;
                }
                if failed!(vkQueueSubmit(self.queue, 1, &submit, self.now.done)) {
                    return Fallback;
                }
                self.texts.letters.submitted(copied);
                self.now.timed = timed;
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
                let result = called!(
                    "vkQueuePresentKHR",
                    (self.extensions.queue_present)(self.queue, &present)
                );
                let outcome = classify_present(result, suboptimal);
                if outcome == Fallback {
                    // Before the wait, which would hide it.
                    fault::note(Fault::Call("vkQueuePresentKHR", result));
                    return Fallback;
                }
                // A program in time waits for the end of its frame, as a second
                // one would only be shown later. A timeout here means the
                // sync objects are in an unknown state, so `recover` rebuilds
                // them, and shows this frame again.
                let step = std::mem::replace(&mut self.submitted, Instant::now()).elapsed();
                let work = (self.decoded + recorded).as_secs_f32() * 1e3 + self.gpu;
                let second = self.pace.second(work, step.as_secs_f32() * 1e3) && may_overlap;
                std::mem::swap(&mut self.now, &mut self.before);
                if !second && !self.settle_both() {
                    return Fallback;
                }
                outcome
            }
        }

        /// Whether the device is lost, as `idle`.
        // SAFETY: same contract as `make_swapchain`.
        unsafe fn drop_swapchain(&mut self) -> bool {
            // SAFETY: the device is idle first; handles are dropped once.
            // If the wait fails, as on a lost device, the teardown goes
            // on: the destroys are no-ops for it.
            unsafe {
                let lost = self.idle();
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
                    self.destroy_pipelines(&swapchain.canvas.all());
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
                lost
            }
        }

        /// All that an upload can bring back.
        // SAFETY: same contract as `make_swapchain`, with no swapchain.
        unsafe fn drop_caches(&mut self) {
            // SAFETY: as this function; the device is idle first.
            unsafe {
                self.drop_descriptors();
                self.drop_scene_buffers();
                self.drop_quads();
            }
        }

        /// A new device in the place of the lost one, with nothing of it but
        /// the window. `false` leaves the lost one, with nothing in it.
        // SAFETY: same contract as `make_swapchain`, with no swapchain: a
        // window has one surface at a time.
        unsafe fn renew(&mut self) -> bool {
            // SAFETY: as this function.
            unsafe { self.drop_caches() };
            let Some(new) = Self::new(self.app) else {
                return false;
            };
            let old = std::mem::replace(self, new);
            self.take_over(old);
            true
        }

        fn take_over(&mut self, mut old: Self) {
            self.window = old.window.take();
            self.extent = old.extent;
            self.wanted = old.wanted;
            self.announced = old.announced;
            self.said = std::mem::take(&mut old.said);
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
                self.drop_caches();
                if !self.pool.is_null() {
                    // Command buffers die with the pool.
                    vkDestroyCommandPool(self.device, self.pool, std::ptr::null());
                    self.pool = NULL;
                    self.now.commands = NULL;
                    self.before.commands = NULL;
                }
                if !self.device.is_null() {
                    // A null one, too.
                    vkDestroyPipelineCache(self.device, self.pipelines, std::ptr::null());
                    self.pipelines = NULL;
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
            window: Box<dyn Window>,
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

    /// The start of the times of `Recovery`.
    static START: std::sync::LazyLock<Instant> = std::sync::LazyLock::new(Instant::now);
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
    fn ensure(surface: &'static dyn Frames, app: App) -> Option<SharedSender> {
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
            .spawn(move || run(surface, app, rx, generation))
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
        window: Box<dyn Window>,
        width: u32,
        height: u32,
        surface: &'static dyn Frames,
        app: App,
    ) -> bool {
        let Some(tx) = ensure(surface, app) else {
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
        ACTIVE.store(false, Ordering::SeqCst);
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        if send(Command::Gone {
            session: session_now(),
            ack: tx,
        }) {
            let _ = rx.recv_timeout(Duration::from_secs(2));
        }
    }

    /// Turns the renderer off, once its swapchain is gone.
    fn give_up(surface: &dyn Frames, renderer: &mut Renderer, broken: Broken, waits: bool) {
        let line = format!("vulkan: Canvas fallback: {}", broken.reason);
        let was_on = renderer.wanted;
        if was_on {
            renderer.log(&line);
        } else {
            // For a program that asks at each frame.
            renderer.log_once(line);
        }
        // SAFETY: the render thread owns these handles, and the swapchain is gone.
        unsafe { renderer.drop_caches() };
        renderer.want(false);
        ACTIVE.store(false, Ordering::SeqCst);
        renderer.waits_for_window = waits;
        if broken.cause == Cause::Device {
            // Nobody uses a lost device again.
            renderer.broken = Some(broken);
        }
        if was_on {
            // For Java, if it was taken before the failure.
            surface.show_again();
        }
    }

    enum Tried {
        Ready,
        /// It failed too, and `broken` says how.
        Again,
        GaveUp,
    }

    /// One try to make good what `broken` says, on a window.
    fn recover(surface: &dyn Frames, renderer: &mut Renderer, recovery: &mut Recovery) -> Tried {
        let Some(mut broken) = renderer.broken.take() else {
            return Tried::Ready;
        };
        // SAFETY: the render thread owns these handles. The swapchain goes
        // first: its teardown waits for the device, so no fence or semaphore is
        // pending when the sync objects are destroyed.
        unsafe {
            if renderer.drop_swapchain() {
                broken.cause = Cause::Device;
            }
            renderer.drop_sync();
        }
        let step = recovery.step(broken.cause, broken.at);
        if step == Step::GiveUp {
            give_up(surface, renderer, broken, recovery.waits_for_window());
            return Tried::GaveUp;
        }
        renderer.log(&format!("vulkan: {step:?} again: {}", broken.reason));
        // SAFETY: as above.
        let ready = unsafe {
            if step == Step::Caches {
                renderer.drop_caches();
            }
            if step == Step::Device && !renderer.renew() {
                broken.reason = explained("no new device");
                give_up(surface, renderer, broken, recovery.waits_for_window());
                return Tried::GaveUp;
            }
            prepare(renderer)
        };
        if ready {
            return Tried::Ready;
        }
        renderer.breaks("no new swapchain");
        Tried::Again
    }

    /// For a request of the program: whether there are images to draw in.
    fn turn_on(surface: &dyn Frames, renderer: &mut Renderer, recovery: &mut Recovery) -> bool {
        if renderer.window.is_none() {
            // Not a failure: the Java painter goes on until there is one.
            renderer.log_once("vulkan: not on: no window yet".into());
            return false;
        }
        recovery.asked();
        renderer.breaks_now();
        // SAFETY: the render thread reads its window.
        if renderer.broken.is_none() && !unsafe { prepare(renderer) } {
            renderer.breaks("no swapchain");
        }
        // It ends, as each kind of failure has one try.
        loop {
            match recover(surface, renderer, recovery) {
                Tried::Ready => return true,
                Tried::Again => {}
                Tried::GaveUp => return false,
            }
        }
    }

    /// Leaves `frame` to the Java painter, and says why once.
    fn refuse(surface: &dyn Frames, renderer: &mut Renderer, frame: &Arc<Frame>, reason: String) {
        // The frames before it end first.
        // SAFETY: the render thread owns these handles.
        if !unsafe { renderer.settle_both() } {
            renderer.log_once(explained("vulkan: a frame does not end"));
        }
        surface.refuse(frame);
        renderer.log_once(format!("vulkan: Canvas draws a frame ({reason})"));
    }

    // SAFETY: `renderer` is owned by the render thread calling this.
    unsafe fn prepare(renderer: &mut Renderer) -> bool {
        // SAFETY: as the callers state.
        unsafe {
            if renderer.swapchain.is_some() {
                return true;
            }
            // What went before is no reason for a failure here.
            fault::forget();
            renderer.make_frame() && renderer.make_swapchain()
        }
    }

    // SAFETY: `renderer` is owned by the render thread calling this.
    unsafe fn recreate(renderer: &mut Renderer) -> bool {
        // SAFETY: as the callers state.
        unsafe {
            // As in `recover`: idle and drop the swapchain before the
            // sync objects, so nothing pending is destroyed under it.
            let lost = renderer.drop_swapchain();
            renderer.drop_sync();
            !lost && prepare(renderer)
        }
    }

    fn apply_resize(
        surface: &dyn Frames,
        renderer: &mut Option<Renderer>,
        width: u32,
        height: u32,
    ) {
        let Some(renderer) = renderer.as_mut() else {
            return;
        };
        renderer.extent = Extent2d { width, height };
        if renderer.swapchain.is_none() || renderer.broken.is_some() {
            return;
        }
        // SAFETY: the render thread reads its window.
        if !unsafe { recreate(renderer) } {
            renderer.breaks("no new swapchain");
        } else if renderer.wanted {
            ACTIVE.store(true, Ordering::SeqCst);
            // The new images have nothing yet.
            surface.show_again();
        }
    }

    fn handle(
        surface: &dyn Frames,
        renderer: &mut Option<Renderer>,
        recovery: &mut Recovery,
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
                        // Then a frame was lost with it.
                        let anew = renderer.broken.is_some();
                        let prepared = on && turn_on(surface, renderer, recovery);
                        // A program that heard `false` never finds it on later.
                        renderer.waits_for_window = false;
                        let ready = prepared && super::set_token_current(token);
                        if ready {
                            renderer.announced = false;
                            renderer.said.clear();
                        }
                        renderer.want(ready);
                        ACTIVE.store(ready, Ordering::SeqCst);
                        if ready && anew {
                            surface.show_again();
                        }
                        if prepared && !ready {
                            renderer.log_once("vulkan: not on: it took too long".into());
                        }
                        if !ready {
                            // SAFETY: the render thread owns the handles, and
                            // no frame uses them after the wait.
                            unsafe {
                                renderer.idle();
                                renderer.drop_scene_buffers();
                            }
                        }
                        ready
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
                    if unsafe { renderer.drop_swapchain() } {
                        renderer.breaks("a new window");
                    }
                    let old = renderer.window.take();
                    renderer.window = Some(window);
                    drop(old);
                    renderer.extent = Extent2d { width, height };
                    renderer.announced = false;
                    recovery.new_window();
                    renderer.breaks_now();
                    let made_good = |it: &mut Broken| !it.cause.outlives_window();
                    if renderer.broken.take_if(made_good).is_some() {
                        // SAFETY: the device is idle. The frame that failed may
                        // have left a semaphore signaled.
                        unsafe { renderer.drop_sync() };
                    }
                    if std::mem::take(&mut renderer.waits_for_window) {
                        renderer.want(true);
                    }
                    if renderer.wanted && renderer.broken.is_none() {
                        // SAFETY: as above.
                        if unsafe { prepare(renderer) } {
                            ACTIVE.store(true, Ordering::SeqCst);
                            // After `ACTIVE`: Java takes no frame from here on.
                            surface.show_again();
                        } else {
                            renderer.breaks("no swapchain for the new window");
                        }
                    }
                }
            }
            Command::Resize { width, height, .. } => {
                // Coalesced by the drain: only the latest applies.
                *resize = Some((width, height));
            }
            Command::Gone { ack, .. } => {
                ACTIVE.store(false, Ordering::SeqCst);
                if let Some(renderer) = renderer.as_mut() {
                    // SAFETY: waits idle before destroying.
                    if unsafe { renderer.drop_swapchain() } {
                        renderer.breaks("the window goes away");
                    }
                    // Released only now, after the teardown above.
                    drop(renderer.window.take());
                }
                let _ = ack.send(());
            }
        }
    }

    fn run(surface: &'static dyn Frames, app: App, commands: Receiver<Command>, generation: u64) {
        RUNNING.store(true, Ordering::SeqCst);
        let mut session = session_now();
        let pen = (app.pen)();
        let mut recovery = Recovery::default();
        let mut renderer = Renderer::new(app);
        if renderer.is_none() {
            let reason = explained("vulkan: Canvas fallback: no instance or device");
            (app.log)(&reason);
        }
        'outer: loop {
            if session_now() != session {
                break 'outer;
            }
            #[cfg(feature = "faults")]
            fault::read_plan(app);
            let ready = renderer.as_ref().is_some_and(Renderer::is_ready);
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
                handle(
                    surface,
                    &mut renderer,
                    &mut recovery,
                    command,
                    &mut session,
                    &mut resize,
                );
                batch += 1;
                if batch >= 128 {
                    break;
                }
            }
            if let Some((width, height)) = resize {
                apply_resize(surface, &mut renderer, width, height);
            }
            if session_now() != session {
                break 'outer;
            }
            // One try after the commands: one of them may have taken the window
            // away, and then it waits for the next one.
            if let Some(renderer) = renderer.as_mut()
                && renderer.wanted
                && renderer.broken.is_some()
                && renderer.window.is_some()
                && matches!(recover(surface, renderer, &mut recovery), Tried::Ready)
                && session_now() == session
            {
                ACTIVE.store(true, Ordering::SeqCst);
                surface.show_again();
                // The program may have turned it off meanwhile.
                continue 'outer;
            }
            let ready = renderer.as_ref().is_some_and(Renderer::is_ready);
            if !ready {
                continue 'outer;
            }
            // Look before taking: a frame this backend refuses
            // stays in the surface for the Java painter.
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
                let Some((extent, turn)) = renderer.swapchain.as_ref().map(|s| (s.extent, s.turn))
                else {
                    continue 'outer;
                };
                let [across, down] = turn.image([extent.width, extent.height]);
                let density = across as f32 / w;
                let screen = Area {
                    // A keyboard takes some of `h`, not of the surface.
                    dp: [w, down as f32 / density],
                    density,
                    turn,
                };
                let decode = |letters: &mut Letters| {
                    crate::gpu::decode(&frame, screen, Refused::EndsFrame, |text, size, color| {
                        let pen = pen.as_deref().ok_or(Unwritten::Never)?;
                        letters.write(pen, text, size, color)
                    })
                };
                let began = Instant::now();
                let mut batch = decode(&mut renderer.texts.letters);
                if batch.unsupported == Some(Unsupported::Texts) {
                    // The image is full: with the texts of this frame alone.
                    renderer.texts.letters.clear();
                    batch = decode(&mut renderer.texts.letters);
                }
                if let Some(refused) = batch.unsupported {
                    refuse(surface, renderer, &frame, format!("{refused:?}"));
                    continue 'outer;
                }
                renderer.decoded = began.elapsed();
                fault::forget();
                // SAFETY: the render thread owns the handles.
                if !unsafe { renderer.settle() } {
                    renderer.breaks("a frame does not end");
                    continue 'outer;
                }
                // SAFETY: textures upload on this thread, and wait for the
                // device; a failure leaves the frame untaken, as above.
                let textures = unsafe {
                    renderer
                        .ensure_textures(&batch, &frame.images)
                        .and_then(|()| renderer.prepare_texts())
                };
                match textures {
                    Ok(()) => {}
                    Err(Trouble::Frame(reason)) => {
                        refuse(surface, renderer, &frame, reason.into());
                        continue 'outer;
                    }
                    Err(Trouble::Device(reason)) => {
                        renderer.breaks(reason);
                        continue 'outer;
                    }
                }
                // SAFETY: as above.
                if !unsafe { renderer.ensure_quads(batch.quads.len()) } {
                    renderer.breaks("no buffer for the shapes");
                    continue 'outer;
                }
                // SAFETY: as above. Also in a program that goes on in 2D.
                unsafe { renderer.drop_dead_meshes() };
                if let Some(scene) = &frame.scene
                    // SAFETY: as above.
                    && let Err(reason) = unsafe { renderer.prepare_scene(scene) }
                {
                    renderer.breaks(reason);
                    continue 'outer;
                }
                if session_now() != session {
                    break 'outer;
                }
                surface.wait_front(Duration::from_millis(100));
                // Still the frame decoded? A new run or a failure may
                // have replaced it while texturing: look again.
                if surface.take_matching(&frame).is_none() {
                    continue 'outer;
                }
                let steady = surface.only_vulkan();
                // SAFETY: the render thread drew the last frame, and
                // `settle` guards the reuse.
                let outcome = unsafe { renderer.draw(&batch, frame.scene.as_ref(), steady) };
                use super::DrawOutcome::{Fallback, Presented, PresentedRecreate, Recreate, Skip};
                if matches!(outcome, Presented | PresentedRecreate) {
                    surface.presented();
                    recovery.presented();
                }
                match outcome {
                    Presented => {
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
                        // SAFETY: as above; a failure is for `recover`.
                        let ready = unsafe { recreate(renderer) };
                        if !ready {
                            renderer.breaks("no new swapchain");
                        }
                    }
                    // After the second that the acquire waited.
                    Skip => {
                        renderer.log_once(explained("vulkan: a frame waits"));
                        surface.show_again();
                    }
                    Recreate => {
                        // SAFETY: as above.
                        let ready = unsafe { recreate(renderer) };
                        if !ready {
                            renderer.breaks("no new swapchain");
                        } else if renderer.wanted {
                            // About a refresh, if it goes on like this.
                            std::thread::sleep(Duration::from_millis(16));
                            surface.show_again();
                        }
                    }
                    Fallback => renderer.breaks("a frame failed to draw"),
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
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        DrawOutcome, Pace, active, classify_acquire, classify_present, current_session, reset,
        set_enabled, ticks,
    };

    #[test]
    fn results_classify() {
        use DrawOutcome::{Fallback, Presented, PresentedRecreate, Recreate, Skip};
        use ash::vk::Result;
        let acquire = |result: Result| classify_acquire(result.as_raw());
        assert_eq!(acquire(Result::SUCCESS), Presented);
        assert_eq!(acquire(Result::NOT_READY), Skip);
        assert_eq!(acquire(Result::TIMEOUT), Skip);
        assert_eq!(acquire(Result::SUBOPTIMAL_KHR), PresentedRecreate);
        assert_eq!(acquire(Result::ERROR_OUT_OF_DATE_KHR), Recreate);
        assert_eq!(acquire(Result::ERROR_INITIALIZATION_FAILED), Fallback);
        let present = |result: Result| classify_present(result.as_raw(), false);
        assert_eq!(present(Result::SUCCESS), Presented);
        assert_eq!(classify_present(0, true), PresentedRecreate);
        assert_eq!(present(Result::SUBOPTIMAL_KHR), PresentedRecreate);
        assert_eq!(present(Result::ERROR_OUT_OF_DATE_KHR), Recreate);
        assert_eq!(present(Result::ERROR_SURFACE_LOST_KHR), Fallback);
    }

    #[test]
    fn a_second_frame_comes_when_one_takes_a_whole_step_and_stays() {
        let mut pace = Pace::new();
        // After so many frames, of so much work and so far apart.
        let mut says = |frames: u32, work: f32, step: f32| {
            (0..frames).fold(false, |_, _| pace.second(work, step))
        };
        assert!(!says(200, 6.0, 16.7), "light");
        assert!(!says(200, 5.0, 60.0), "late for another reason");
        assert!(!says(200, 13.5, 16.7));
        assert!(!says(1, 100.0, 100.0), "one long frame");
        assert!(!says(200, 13.5, 16.7));
        // The time of the GPU is read one frame in five: a long one counts for
        // five frames.
        assert!(!says(5, 60.0, 16.7));
        assert!(!says(200, 13.5, 16.7), "one long frame of the GPU");
        assert!(!says(200, 14.0, 16.7));
        assert!(!says(1, 100.0, 100.0));
        assert!(!says(4, 100.0, 16.7));
        assert!(!says(200, 14.0, 16.7), "one frame of 100 ms");
        assert!(says(60, 16.0, 17.7));
        assert!(says(500, 16.0, 16.7));
        assert!(says(500, 13.5, 16.7), "between the two limits");
        assert!(says(1, 5.0, 500.0), "one long step");
        assert!(says(500, 13.5, 16.7));
        assert!(says(50, 6.0, 16.7));
        assert!(!says(50, 6.0, 16.7));
    }

    #[test]
    fn the_clock_of_the_gpu_goes_around() {
        assert_eq!(ticks([(1 << 36) - 2, 3], 36), Some(5));
        assert_eq!(ticks([u64::MAX - 1, 3], 64), Some(5));
        assert_eq!(ticks([9, 7], 36), None, "out of order");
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
            include_bytes!("../shaders/plain_frag.spv"),
            include_bytes!("../shaders/large_vert.spv"),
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
        use super::choose_format;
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
