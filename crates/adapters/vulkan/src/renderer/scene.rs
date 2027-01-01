//! The meshes of a frame: one pass with a depth buffer that draws them and
//! then the shapes of `Canvas` over them. The first frame that has a mesh
//! makes it all, so a program with none has no depth buffer.
//!
//! The parts of a frame are the instances of one buffer, so all the parts
//! with one mesh are one draw. Two frames may be in flight, each with its
//! buffer; one depth image is enough, as the pass waits for the one before.

use std::ffi::c_void;
use std::sync::{Arc, Weak};

use super::fault::{failed, forget, missing};
use super::flight::COLOR_OUTPUT;
use super::{
    AttachmentDescription, AttachmentReference, BYTES_4, BufferCreateInfo, CanvasPipelines,
    ClearValue, DEPTH_ASPECT, DEVICE_LOCAL, Extent3d, FLOATS_4, FormatProperties,
    FramebufferCreateInfo, Handle, ImageCreateInfo, ImageViewCreateInfo, MemoryAllocateInfo,
    MemoryRequirements, NULL, PipelineSpec, RenderPassCreateInfo, Renderer, STAGE_VERTEX, Spv,
    SubpassDependency, SubpassDescription, SubresourceRange, Swapchain, VISIBLE_AND_COHERENT,
    VertexAttribute, VertexBinding, vkAllocateMemory, vkBindBufferMemory, vkBindImageMemory,
    vkCmdBindPipeline, vkCmdBindVertexBuffers, vkCreateBuffer, vkCreateFramebuffer, vkCreateImage,
    vkCreateImageView, vkCreateRenderPass, vkDestroyBuffer, vkDestroyFramebuffer, vkDestroyImage,
    vkDestroyImageView, vkDestroyRenderPass, vkFreeMemory, vkGetBufferMemoryRequirements,
    vkGetImageMemoryRequirements, vkGetPhysicalDeviceFormatProperties, vkMapMemory,
};
use crate::scene::{Drawn, Instance, MAX_PARTS};
use micro_canvas::mesh::{self, Mesh};

/// 32-bit floats, or 24 bits: every device draws to one of the two (the
/// table of required formats of the specification).
const DEPTH_FORMATS: [i32; 2] = [126, 125];
const FLOATS_3: i32 = 106;

/// Everything is nearer than this.
pub(super) const CLEAR_DEPTH: ClearValue = ClearValue {
    color: [1.0, 0.0, 0.0, 0.0],
};

/// `VkPipelineDepthStencilStateCreateInfo`, with no stencil.
#[repr(C)]
pub(super) struct DepthState {
    pub(super) s_type: i32,
    pub(super) next: *const c_void,
    pub(super) flags: u32,
    pub(super) test: u32,
    pub(super) write: u32,
    pub(super) compare: i32,
    pub(super) bounds_test: u32,
    pub(super) stencil_test: u32,
    pub(super) stencil: [u32; 14],
    pub(super) bounds: [f32; 2],
}

const _: () = {
    assert!(std::mem::size_of::<Instance>() == 52);
    // The least that a device has for the push constants is 128 bytes.
    assert!(std::mem::size_of::<PushedView>() == 112);
};

impl DepthState {
    /// `on` tests and writes (what is less is nearer); off does neither.
    fn new(on: bool) -> Self {
        DepthState {
            s_type: 25,
            next: std::ptr::null(),
            flags: 0,
            test: on.into(),
            write: on.into(),
            compare: 1,
            bounds_test: 0,
            stencil_test: 0,
            stencil: [0; 14],
            bounds: [0.0, 1.0],
        }
    }
}

/// What `scene.vert` reads for a whole frame.
#[repr(C)]
struct PushedView {
    view: [[f32; 4]; 4],
    to_sun: [f32; 4],
    sun: [f32; 4],
    ambient: [f32; 4],
}

#[cfg_attr(target_os = "android", link(name = "vulkan"))]
unsafe extern "C" {
    pub(super) fn vkCmdBindIndexBuffer(
        commands: Handle,
        buffer: Handle,
        offset: u64,
        index_type: i32,
    );
    pub(super) fn vkCmdPushConstants(
        commands: Handle,
        layout: Handle,
        stage_flags: u32,
        offset: u32,
        size: u32,
        values: *const c_void,
    );
    pub(super) fn vkCmdDrawIndexed(
        commands: Handle,
        index_count: u32,
        instance_count: u32,
        first_index: u32,
        vertex_offset: i32,
        first_instance: u32,
    );
}

/// What goes with the images of a swapchain. A null handle was not made.
pub(super) struct Target {
    depth: Handle,
    depth_memory: Handle,
    depth_view: Handle,
    pass: Handle,
    framebuffers: Vec<Handle>,
    /// The pipelines, each with its layout.
    meshes: (Handle, Handle),
    canvas: Option<CanvasPipelines>,
}

impl Target {
    /// The pass, the framebuffer of an image, and the pipelines of the shapes.
    pub(super) fn pass(&self, image: usize) -> Option<(Handle, Handle, CanvasPipelines)> {
        let framebuffer = self.framebuffers[image];
        Some((self.pass, framebuffer, self.canvas?))
    }
}

/// A buffer in memory that the processor writes; `mapped` is its bytes.
pub(super) struct HostBuffer {
    pub(super) handle: Handle,
    memory: Handle,
    pub(super) mapped: *mut u8,
    pub(super) size: usize,
}

struct Uploaded {
    token: u64,
    /// Nobody can draw the mesh again once this is gone.
    mesh: Weak<Mesh>,
    buffer: HostBuffer,
}

/// What stays from one swapchain to the next.
#[derive(Default)]
pub(super) struct Buffers {
    meshes: Vec<Uploaded>,
}

fn color(word: u32) -> [f32; 4] {
    let [blue, green, red, _] = word.to_le_bytes();
    [red, green, blue, 255].map(|channel| f32::from(channel) / 255.0)
}

impl Renderer {
    /// Makes what `scene` needs before its frame is taken. An error leaves
    /// nothing half made.
    // SAFETY: called on the render thread, which owns every handle, after
    // `settle`.
    pub(super) unsafe fn prepare_scene(
        &mut self,
        scene: &Drawn,
    ) -> std::result::Result<(), &'static str> {
        // SAFETY: as this function.
        unsafe {
            let Some(swapchain) = self.swapchain.as_deref() else {
                return Err("no swapchain for the meshes");
            };
            if swapchain.scene.is_none() {
                let target = self.make_scene_target(swapchain);
                let target = target.ok_or("no depth buffer for the meshes")?;
                if let Some(swapchain) = self.swapchain.as_deref_mut() {
                    swapchain.scene = Some(target);
                }
            }
            if self.now.instances.is_none() {
                let size = MAX_PARTS * size_of::<Instance>();
                let made = self.make_host_buffer(size, super::super::USAGE_VERTEX_BUFFER);
                self.now.instances = Some(made.ok_or("no buffer for the meshes")?);
            }
            for mesh in scene.meshes.values() {
                let there = |made: &Uploaded| made.token == mesh.token();
                if !self.scene.meshes.iter().any(there) {
                    let made = self.upload_mesh(mesh).ok_or("a mesh did not upload")?;
                    self.scene.meshes.push(made);
                }
            }
            Ok(())
        }
    }

    // SAFETY: as `prepare_scene`.
    pub(super) unsafe fn drop_dead_meshes(&mut self) {
        let dead = |made: &mut Uploaded| made.mesh.strong_count() == 0;
        let dead: Vec<_> = self.scene.meshes.extract_if(.., dead).collect();
        if dead.is_empty() {
            return;
        }
        // SAFETY: no frame uses them after the wait.
        unsafe {
            self.idle();
            for made in dead {
                self.destroy_host_buffer(&made.buffer);
            }
        }
    }

    // SAFETY: as `prepare_scene`.
    unsafe fn upload_mesh(&self, mesh: &Arc<Mesh>) -> Option<Uploaded> {
        const INDEX_AND_VERTEX: u32 = 0x40 | 0x80;
        let data = mesh.data();
        // SAFETY: the buffer has the size of `data`, and no frame reads it yet.
        unsafe {
            let buffer = self.make_host_buffer(data.len(), INDEX_AND_VERTEX)?;
            std::ptr::copy_nonoverlapping(data.as_ptr(), buffer.mapped, data.len());
            Some(Uploaded {
                token: mesh.token(),
                mesh: Arc::downgrade(mesh),
                buffer,
            })
        }
    }

    /// A buffer in memory that is mapped until it is destroyed, and coherent:
    /// a submit makes what was written before it visible to the device.
    // SAFETY: as `prepare_scene`.
    pub(super) unsafe fn make_host_buffer(&self, size: usize, usage: u32) -> Option<HostBuffer> {
        let info = BufferCreateInfo {
            s_type: 12,
            next: std::ptr::null(),
            flags: 0,
            size: size as u64,
            usage,
            sharing_mode: 0,
            queue_family_index_count: 0,
            queue_family_indices: std::ptr::null(),
        };
        let mut made = HostBuffer {
            handle: NULL,
            memory: NULL,
            mapped: std::ptr::null_mut(),
            size,
        };
        // SAFETY: each step is checked, and a failure destroys the ones before.
        unsafe {
            if failed!(vkCreateBuffer(
                self.device,
                &info,
                std::ptr::null(),
                &mut made.handle
            )) {
                return None;
            }
            let mut needs: MemoryRequirements = std::mem::zeroed();
            vkGetBufferMemoryRequirements(self.device, made.handle, &mut needs);
            made.memory = self.allocate(&needs, &[VISIBLE_AND_COHERENT]);
            let mut mapped = std::ptr::null_mut();
            if made.memory.is_null()
                || failed!(vkBindBufferMemory(self.device, made.handle, made.memory, 0))
                || failed!(vkMapMemory(
                    self.device,
                    made.memory,
                    0,
                    u64::MAX,
                    0,
                    &mut mapped
                ))
            {
                self.destroy_host_buffer(&made);
                return None;
            }
            made.mapped = mapped.cast();
        }
        Some(made)
    }

    /// Memory with the first of the `wanted` properties that the device has
    /// and gives, or null.
    // SAFETY: as `prepare_scene`.
    unsafe fn allocate(&self, needs: &MemoryRequirements, wanted: &[u32]) -> Handle {
        missing("type of memory");
        for want in wanted {
            let Some(memory_type_index) = self.find_memory(needs, *want) else {
                continue;
            };
            let info = MemoryAllocateInfo {
                s_type: 5,
                next: std::ptr::null(),
                allocation_size: needs.size,
                memory_type_index,
            };
            let mut memory = NULL;
            let none = std::ptr::null();
            // SAFETY: the result is checked: what failed gives no handle.
            if !unsafe { failed!(vkAllocateMemory(self.device, &info, none, &mut memory)) } {
                forget();
                return memory;
            }
        }
        NULL
    }

    // SAFETY: as `prepare_scene`; the caller gives the handles up.
    pub(super) unsafe fn destroy_host_buffer(&self, buffer: &HostBuffer) {
        // SAFETY: to free memory unmaps it, and a null handle is ignored.
        unsafe {
            vkDestroyBuffer(self.device, buffer.handle, std::ptr::null());
            vkFreeMemory(self.device, buffer.memory, std::ptr::null());
        }
    }

    // SAFETY: as `prepare_scene`, once the device is idle.
    pub(super) unsafe fn drop_scene_buffers(&mut self) {
        let Buffers { meshes } = std::mem::take(&mut self.scene);
        let meshes = meshes.into_iter().map(|made| made.buffer);
        let instances = [self.now.instances.take(), self.before.instances.take()];
        for buffer in instances.into_iter().flatten().chain(meshes) {
            // SAFETY: as this function.
            unsafe { self.destroy_host_buffer(&buffer) };
        }
    }

    // SAFETY: as `prepare_scene`.
    unsafe fn make_scene_target(&self, swapchain: &Swapchain) -> Option<Target> {
        let mut target = Target {
            depth: NULL,
            depth_memory: NULL,
            depth_view: NULL,
            pass: NULL,
            framebuffers: Vec::new(),
            meshes: (NULL, NULL),
            canvas: None,
        };
        // SAFETY: as this function; `target` has what a failed step left.
        unsafe {
            let made = self.fill_scene_target(&mut target, swapchain);
            if made.is_none() {
                self.destroy_scene_target(&target);
            }
            made.map(|()| target)
        }
    }

    // SAFETY: as `prepare_scene`.
    unsafe fn fill_scene_target(&self, target: &mut Target, swapchain: &Swapchain) -> Option<()> {
        const DEPTH_ATTACHMENT_FEATURE: u32 = 0x200;
        // The depth never leaves the pass, so a phone may need no memory.
        const DEPTH_AND_TRANSIENT: u32 = 0x20 | 0x40;
        const LAZILY_ALLOCATED: u32 = 0x10;
        let device = self.device;
        // SAFETY: each create is checked and its handle goes to `target`; the
        // structs that a call points to live until it returns.
        unsafe {
            let found = DEPTH_FORMATS.into_iter().find(|format| {
                let mut has: FormatProperties = std::mem::zeroed();
                vkGetPhysicalDeviceFormatProperties(self.physical, *format, &mut has);
                has.optimal_tiling_features & DEPTH_ATTACHMENT_FEATURE != 0
            });
            let Some(format) = found else {
                missing("depth format");
                return None;
            };
            let image = ImageCreateInfo {
                s_type: 14,
                next: std::ptr::null(),
                flags: 0,
                image_type: 1,
                format,
                extent: Extent3d {
                    width: swapchain.extent.width,
                    height: swapchain.extent.height,
                    depth: 1,
                },
                mip_levels: 1,
                array_layers: 1,
                samples: 1,
                tiling: 0,
                usage: DEPTH_AND_TRANSIENT,
                sharing_mode: 0,
                queue_family_index_count: 0,
                queue_family_indices: std::ptr::null(),
                initial_layout: 0,
            };
            let mut made = NULL;
            if failed!(vkCreateImage(device, &image, std::ptr::null(), &mut made)) {
                return None;
            }
            target.depth = made;
            let mut needs: MemoryRequirements = std::mem::zeroed();
            vkGetImageMemoryRequirements(device, target.depth, &mut needs);
            target.depth_memory = self.allocate(&needs, &[LAZILY_ALLOCATED, DEVICE_LOCAL, 0]);
            if target.depth_memory.is_null()
                || failed!(vkBindImageMemory(
                    device,
                    target.depth,
                    target.depth_memory,
                    0
                ))
            {
                return None;
            }
            let view = ImageViewCreateInfo {
                s_type: 15,
                next: std::ptr::null(),
                flags: 0,
                image: target.depth,
                view_type: 1,
                format,
                components: super::super::TEXTURE_COMPONENTS,
                subresource_range: SubresourceRange::whole(DEPTH_ASPECT),
            };
            let mut made = NULL;
            if failed!(vkCreateImageView(
                device,
                &view,
                std::ptr::null(),
                &mut made
            )) {
                return None;
            }
            target.depth_view = made;
            target.pass = self.make_scene_pass(swapchain.format, format)?;
            for (color_view, _) in &swapchain.views {
                let attachments = [*color_view, target.depth_view];
                let info = FramebufferCreateInfo {
                    s_type: 37,
                    next: std::ptr::null(),
                    flags: 0,
                    render_pass: target.pass,
                    attachment_count: 2,
                    attachments: attachments.as_ptr(),
                    width: swapchain.extent.width,
                    height: swapchain.extent.height,
                    layers: 1,
                };
                let mut framebuffer = NULL;
                if failed!(vkCreateFramebuffer(
                    device,
                    &info,
                    std::ptr::null(),
                    &mut framebuffer
                )) {
                    return None;
                }
                target.framebuffers.push(framebuffer);
            }
            target.meshes = self.make_mesh_pipeline(target.pass)?;
            let no_depth = DepthState::new(false);
            target.canvas = Some(self.make_canvas_pipelines(target.pass, Some(&no_depth))?);
        }
        Some(())
    }

    // SAFETY: as `prepare_scene`.
    unsafe fn make_scene_pass(&self, color: i32, depth: i32) -> Option<Handle> {
        const EARLY_DEPTH: u32 = 0x100;
        const LATE_DEPTH: u32 = 0x200;
        const COLOR_WRITE: u32 = 0x100;
        const DEPTH_READ: u32 = 0x200;
        const DEPTH_WRITE: u32 = 0x400;
        let cleared = |format, store_op, final_layout| AttachmentDescription {
            flags: 0,
            format,
            samples: 1,
            load_op: 1,
            store_op,
            stencil_load_op: 2,
            stencil_store_op: 1,
            initial_layout: 0,
            final_layout,
        };
        let attachments = [cleared(color, 0, 1000001002), cleared(depth, 1, 3)];
        let color = AttachmentReference {
            attachment: 0,
            layout: 2,
        };
        let depth = AttachmentReference {
            attachment: 1,
            layout: 3,
        };
        let subpass = SubpassDescription {
            flags: 0,
            bind_point: 0,
            input_count: 0,
            inputs: std::ptr::null(),
            color_count: 1,
            colors: &color,
            resolves: std::ptr::null(),
            depth_stencil: &depth,
            preserve_count: 0,
            preserves: std::ptr::null(),
        };
        // The clear of the depth comes after its writes of the frame before,
        // and that of the color after the image is there (`stage` of `draw`).
        let dependency = SubpassDependency {
            src_subpass: u32::MAX,
            dst_subpass: 0,
            src_stage_mask: COLOR_OUTPUT | LATE_DEPTH,
            dst_stage_mask: COLOR_OUTPUT | EARLY_DEPTH | LATE_DEPTH,
            src_access_mask: DEPTH_WRITE,
            dst_access_mask: COLOR_WRITE | DEPTH_READ | DEPTH_WRITE,
            dependency_flags: 0,
        };
        let info = RenderPassCreateInfo {
            s_type: 38,
            next: std::ptr::null(),
            flags: 0,
            attachment_count: 2,
            attachments: attachments.as_ptr(),
            subpass_count: 1,
            subpasses: &subpass,
            dependency_count: 1,
            dependencies: &dependency,
        };
        let mut pass = NULL;
        let none = std::ptr::null();
        // SAFETY: what `info` points to lives until the call returns.
        let failed = unsafe { failed!(vkCreateRenderPass(self.device, &info, none, &mut pass)) };
        (!failed).then_some(pass)
    }

    // SAFETY: as `prepare_scene`.
    unsafe fn make_mesh_pipeline(&self, pass: Handle) -> Option<(Handle, Handle)> {
        const VERTEX: Spv<3064> = Spv(*include_bytes!("../../shaders/scene_vert.spv"));
        const FRAGMENT: Spv<564> = Spv(*include_bytes!("../../shaders/scene_frag.spv"));
        let attribute = |location, binding, format, offset| VertexAttribute {
            location,
            binding,
            format,
            offset,
        };
        let spec = PipelineSpec {
            name: "scene",
            vertex: &VERTEX.0,
            fragment: &FRAGMENT.0,
            bindings: &[
                VertexBinding {
                    binding: 0,
                    stride: mesh::VERTEX as u32,
                    input_rate: 0,
                },
                VertexBinding {
                    binding: 1,
                    stride: size_of::<Instance>() as u32,
                    input_rate: 1,
                },
            ],
            attributes: &[
                attribute(0, 0, FLOATS_3, 0),
                attribute(1, 0, FLOATS_3, 12),
                attribute(2, 0, BYTES_4, 24),
                attribute(3, 1, FLOATS_4, 0),
                attribute(4, 1, FLOATS_4, 16),
                attribute(5, 1, FLOATS_4, 32),
                attribute(6, 1, BYTES_4, 48),
            ],
            // The back: `make_pipeline` has counterclockwise as the front.
            cull_mode: 0x2,
            depth: Some(&DepthState::new(true)),
            sets: &[],
            push_constant_bytes: size_of::<PushedView>() as u32,
        };
        // SAFETY: as this function.
        unsafe { self.make_pipeline(pass, &spec) }
    }

    // SAFETY: as `prepare_scene`, once the device is idle.
    pub(super) unsafe fn destroy_scene_target(&self, target: &Target) {
        let device = self.device;
        // SAFETY: a null handle, of what was not made, is ignored.
        unsafe {
            self.destroy_pipelines(&[target.meshes]);
            if let Some(canvas) = target.canvas {
                self.destroy_pipelines(&canvas.all());
            }
            for framebuffer in &target.framebuffers {
                vkDestroyFramebuffer(device, *framebuffer, std::ptr::null());
            }
            vkDestroyRenderPass(device, target.pass, std::ptr::null());
            vkDestroyImageView(device, target.depth_view, std::ptr::null());
            vkDestroyImage(device, target.depth, std::ptr::null());
            vkFreeMemory(device, target.depth_memory, std::ptr::null());
        }
    }

    /// Records the meshes of a frame that `prepare_scene` was for.
    // SAFETY: inside the pass of `target`, with the viewport set, after
    // `settle`.
    pub(super) unsafe fn draw_scene(&self, scene: &Drawn, target: &Target, swapchain: &Swapchain) {
        const INDEX_16: i32 = 0;
        let Some(instances) = &self.now.instances else {
            return;
        };
        let (parts, runs) = scene.runs();
        let view = &scene.view;
        let [x, y, z] = view.to_sun;
        let sides = [swapchain.extent.width, swapchain.extent.height];
        let pushed = PushedView {
            view: view.camera.matrix(swapchain.turn, sides),
            to_sun: [x, y, z, 0.0],
            sun: color(view.sun),
            ambient: color(view.ambient),
        };
        // SAFETY: a frame has `MAX_PARTS` parts at most, for which the buffer
        // was made; a mesh was checked, so its indexes stay in its vertices.
        unsafe {
            let room = instances.mapped.cast::<Instance>();
            std::ptr::copy_nonoverlapping(parts.as_ptr(), room, parts.len());
            let (pipeline, layout) = target.meshes;
            vkCmdBindPipeline(self.now.commands, 0, pipeline);
            vkCmdPushConstants(
                self.now.commands,
                layout,
                STAGE_VERTEX as u32,
                0,
                size_of::<PushedView>() as u32,
                std::ptr::from_ref(&pushed).cast(),
            );
            for run in &runs {
                let Some(mesh) = scene.meshes.get(&run.mesh) else {
                    continue;
                };
                let made = self.scene.meshes.iter();
                let Some(made) = { made }.find(|made| made.token == mesh.token()) else {
                    continue;
                };
                let buffers = [made.buffer.handle, instances.handle];
                // Not a first instance, as in the draw of the shapes.
                let offsets = [0, u64::from(run.first) * size_of::<Instance>() as u64];
                vkCmdBindVertexBuffers(self.now.commands, 0, 2, buffers.as_ptr(), offsets.as_ptr());
                let start = mesh.index_start() as u64;
                vkCmdBindIndexBuffer(self.now.commands, made.buffer.handle, start, INDEX_16);
                let indexes = mesh.indexes() as u32;
                vkCmdDrawIndexed(self.now.commands, indexes, run.count, 0, 0, 0);
            }
        }
    }
}
