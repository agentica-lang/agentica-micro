//! The declarations of this adapter against those of `ash`, which come from the
//! registry of Vulkan. The sources are read too: a struct or a function that is
//! in no table fails, and so does a number with no row or with another value. A
//! row may have several values, and each is good wherever its name appears. Not
//! seen: numbers in the arguments of a call, and locals.

use std::any::type_name;
use std::collections::{BTreeMap, BTreeSet};
use std::mem::{align_of, offset_of, size_of};

use ash::vk;

use super::android::AndroidSurfaceCreateInfo;
use super::metal::MetalSurfaceCreateInfo;
use super::scene::{DepthState, vkCmdBindIndexBuffer, vkCmdDrawIndexed, vkCmdPushConstants};
use super::*;
use crate::gpu::Turn;

const SOURCES: [(&str, &str); 7] = [
    ("lib.rs", include_str!("../lib.rs")),
    ("android.rs", include_str!("android.rs")),
    ("fault.rs", include_str!("fault.rs")),
    ("flight.rs", include_str!("flight.rs")),
    ("letters.rs", include_str!("letters.rs")),
    ("metal.rs", include_str!("metal.rs")),
    ("scene.rs", include_str!("scene.rs")),
];

/// Where a field starts, its size, and whether it is of floats.
type Place = (usize, usize, bool);

struct Struct {
    name: &'static str,
    /// Its size and alignment, here and in `ash`.
    whole: [(usize, usize); 2],
    fields: Vec<(&'static str, Place, Place)>,
    /// The `s_type`, in one that has it.
    tag: Option<i64>,
}

fn size<S, F>(_: fn(&S) -> &F) -> usize {
    size_of::<F>()
}

fn floats<S, F>(_: fn(&S) -> &F) -> bool {
    let name = type_name::<F>();
    name.contains("f32") && !name.contains('*')
}

macro_rules! structs {
    ($($ours:ident = $theirs:ident {
        $($field:ident $(: $first:ident $(. $in:ident)? $(+ $more:ident)?)?),*
    })*) => {
        [$({
            // Does not compile when a field is missing in the table.
            let _ = |it: $ours| { let $ours { $($field: _),* } = it; };
            Struct {
                name: stringify!($ours),
                whole: [
                    (size_of::<$ours>(), align_of::<$ours>()),
                    (size_of::<vk::$theirs>(), align_of::<vk::$theirs>()),
                ],
                fields: vec![$((
                    stringify!($field),
                    (
                        offset_of!($ours, $field),
                        size::<$ours, _>(|it| &it.$field),
                        floats::<$ours, _>(|it| &it.$field),
                    ),
                    structs!(@$theirs $field $(: $first $(. $in)? $(+ $more)?)?),
                )),*],
                tag: None,
            }
        }),*]
    };
    (@$theirs:ident $field:ident) => { structs!(@$theirs $field: $field) };
    (@$theirs:ident $field:ident: $first:ident $(. $in:ident)? $(+ $more:ident)?) => {
        (
            offset_of!(vk::$theirs, $first $(. $in)?),
            size::<vk::$theirs, _>(|it| &it.$first $(. $in)?)
                $(+ size::<vk::$theirs, _>(|it| &it.$more))?,
            floats::<vk::$theirs, _>(|it| &it.$first $(. $in)?),
        )
    };
}

/// Those with an `s_type` and a `next`, which the rows leave out.
macro_rules! tagged {
    ($($ours:ident = $theirs:ident { $($fields:tt)* })*) => {
        [$({
            let [it] = structs! { $ours = $theirs { s_type, next: p_next, $($fields)* } };
            let tag = <vk::$theirs as vk::TaggedStructure>::STRUCTURE_TYPE.as_raw();
            Struct { tag: Some(tag.into()), ..it }
        }),*]
    };
}

#[rustfmt::skip]
#[allow(deprecated)]
fn all_structs() -> Vec<Struct> {
    let tagged = tagged! {
        ApplicationInfo = ApplicationInfo { name: p_application_name, version: application_version,
            engine_name: p_engine_name, engine_version, api_version }
        InstanceCreateInfo = InstanceCreateInfo { flags, application_info: p_application_info,
            enabled_layer_count, layers: pp_enabled_layer_names, enabled_extension_count,
            extensions: pp_enabled_extension_names }
        QueryPoolCreateInfo = QueryPoolCreateInfo { flags, kind: query_type, count: query_count,
            statistics: pipeline_statistics }
        AndroidSurfaceCreateInfo = AndroidSurfaceCreateInfoKHR { flags, window }
        MetalSurfaceCreateInfo = MetalSurfaceCreateInfoEXT { flags, layer: p_layer }
        DeviceQueueCreateInfo = DeviceQueueCreateInfo { flags, queue_family_index, queue_count,
            priorities: p_queue_priorities }
        DeviceCreateInfo = DeviceCreateInfo { flags, queue_create_info_count,
            queue_create_infos: p_queue_create_infos, enabled_layer_count,
            layers: pp_enabled_layer_names, enabled_extension_count,
            extensions: pp_enabled_extension_names, enabled_features: p_enabled_features }
        SwapchainCreateInfo = SwapchainCreateInfoKHR { flags, surface, min_image_count,
            image_format, image_color_space, image_extent, image_array_layers, image_usage,
            sharing_mode: image_sharing_mode, queue_family_index_count,
            queue_family_indices: p_queue_family_indices, pre_transform, composite_alpha,
            present_mode, clipped, old_swapchain }
        ImageViewCreateInfo = ImageViewCreateInfo { flags, image, view_type, format, components,
            subresource_range }
        RenderPassCreateInfo = RenderPassCreateInfo { flags, attachment_count,
            attachments: p_attachments, subpass_count, subpasses: p_subpasses, dependency_count,
            dependencies: p_dependencies }
        FramebufferCreateInfo = FramebufferCreateInfo { flags, render_pass, attachment_count,
            attachments: p_attachments, width, height, layers }
        ShaderModuleCreateInfo = ShaderModuleCreateInfo { flags, code_size, code: p_code }
        ShaderStageCreateInfo = PipelineShaderStageCreateInfo { flags, stage, module, name: p_name,
            specialization: p_specialization_info }
        PipelineShaderStageState = GraphicsPipelineCreateInfo { flags, stage_count,
            stages: p_stages, vertex_input: p_vertex_input_state,
            input_assembly: p_input_assembly_state, tessellation: p_tessellation_state,
            viewport: p_viewport_state, rasterization: p_rasterization_state,
            multisample: p_multisample_state, depth_stencil: p_depth_stencil_state,
            color_blend: p_color_blend_state, dynamic: p_dynamic_state, layout, render_pass,
            subpass, base_pipeline_handle, base_pipeline_index }
        CommandBufferBeginInfo = CommandBufferBeginInfo { flags, inheritance: p_inheritance_info }
        VertexInputState = PipelineVertexInputStateCreateInfo { flags,
            binding_count: vertex_binding_description_count,
            bindings: p_vertex_binding_descriptions,
            attribute_count: vertex_attribute_description_count,
            attributes: p_vertex_attribute_descriptions }
        InputAssemblyState = PipelineInputAssemblyStateCreateInfo { flags, topology,
            primitive_restart: primitive_restart_enable }
        ViewportState = PipelineViewportStateCreateInfo { flags, viewport_count,
            viewports: p_viewports, scissor_count, scissors: p_scissors }
        RasterizationState = PipelineRasterizationStateCreateInfo { flags,
            depth_clamp: depth_clamp_enable, discard: rasterizer_discard_enable, polygon_mode,
            cull_mode, front_face, depth_bias_enable,
            depth_bias_constant: depth_bias_constant_factor, depth_bias_clamp,
            depth_bias_slope: depth_bias_slope_factor, line_width }
        MultisampleState = PipelineMultisampleStateCreateInfo { flags,
            samples: rasterization_samples, sample_shading: sample_shading_enable,
            min_sample_shading, sample_mask: p_sample_mask,
            alpha_to_coverage: alpha_to_coverage_enable, alpha_to_one: alpha_to_one_enable }
        ColorBlendState = PipelineColorBlendStateCreateInfo { flags, logic_op_enable, logic_op,
            attachment_count, attachments: p_attachments, blend_constants }
        DynamicState = PipelineDynamicStateCreateInfo { flags, dynamic_count: dynamic_state_count,
            dynamics: p_dynamic_states }
        PipelineLayoutCreateInfo = PipelineLayoutCreateInfo { flags, set_layout_count,
            set_layouts: p_set_layouts, push_constant_count: push_constant_range_count,
            push_constants: p_push_constant_ranges }
        PipelineCacheCreateInfo = PipelineCacheCreateInfo { flags, initial_data_size,
            initial_data: p_initial_data }
        BufferCreateInfo = BufferCreateInfo { flags, size, usage, sharing_mode,
            queue_family_index_count, queue_family_indices: p_queue_family_indices }
        MemoryAllocateInfo = MemoryAllocateInfo { allocation_size, memory_type_index }
        CommandPoolCreateInfo = CommandPoolCreateInfo { flags, queue_family_index }
        CommandBufferAllocateInfo = CommandBufferAllocateInfo { command_pool, level,
            count: command_buffer_count }
        RenderPassBeginInfo = RenderPassBeginInfo { render_pass, framebuffer,
            render_area_offset: render_area.offset, render_area_extent: render_area.extent,
            clear_value_count, clear_values: p_clear_values }
        SubmitInfo = SubmitInfo { wait_count: wait_semaphore_count, waits: p_wait_semaphores,
            wait_stages: p_wait_dst_stage_mask, command_count: command_buffer_count,
            commands: p_command_buffers, signal_count: signal_semaphore_count,
            signals: p_signal_semaphores }
        PresentInfo = PresentInfoKHR { wait_count: wait_semaphore_count, waits: p_wait_semaphores,
            swapchain_count, swapchains: p_swapchains, images: p_image_indices, results: p_results
            }
        SemaphoreCreateInfo = SemaphoreCreateInfo { flags }
        FenceCreateInfo = FenceCreateInfo { flags }
        ImageCreateInfo = ImageCreateInfo { flags, image_type, format, extent, mip_levels,
            array_layers, samples, tiling, usage, sharing_mode, queue_family_index_count,
            queue_family_indices: p_queue_family_indices, initial_layout }
        ImageMemoryBarrier = ImageMemoryBarrier { src_access_mask, dst_access_mask, old_layout,
            new_layout, src_queue_family_index, dst_queue_family_index, image, subresource_range }
        DescriptorSetLayoutCreateInfo = DescriptorSetLayoutCreateInfo { flags, binding_count,
            bindings: p_bindings }
        DescriptorPoolCreateInfo = DescriptorPoolCreateInfo { flags, max_sets, pool_size_count,
            pool_sizes: p_pool_sizes }
        DescriptorSetAllocateInfo = DescriptorSetAllocateInfo { descriptor_pool,
            descriptor_set_count, set_layouts: p_set_layouts }
        WriteDescriptorSet = WriteDescriptorSet { dst_set, dst_binding, dst_array_element,
            descriptor_count, descriptor_type, image_info: p_image_info,
            buffer_info: p_buffer_info, texel_buffer_view: p_texel_buffer_view }
        SamplerCreateInfo = SamplerCreateInfo { flags, mag_filter, min_filter, mipmap_mode,
            address_mode_u, address_mode_v, address_mode_w, mip_lod_bias, anisotropy_enable,
            max_anisotropy, compare_enable, compare_op, min_lod, max_lod, border_color,
            unnormalized_coordinates }
        DepthState = PipelineDepthStencilStateCreateInfo { flags, test: depth_test_enable,
            write: depth_write_enable, compare: depth_compare_op,
            bounds_test: depth_bounds_test_enable, stencil_test: stencil_test_enable,
            stencil: front + back, bounds: min_depth_bounds + max_depth_bounds }
    };
    let plain = structs! {
        Extent2d = Extent2D { width, height }
        SurfaceCapabilities = SurfaceCapabilitiesKHR { min_image_count, max_image_count,
            current_extent, min_image_extent, max_image_extent, max_image_array_layers,
            supported_transforms, current_transform, supported_composite_alpha,
            supported_usage_flags }
        SurfaceFormat = SurfaceFormatKHR { format, color_space }
        QueueFamily = QueueFamilyProperties { flags: queue_flags, queue_count,
            timestamp_bits: timestamp_valid_bits, granularity: min_image_transfer_granularity }
        AttachmentDescription = AttachmentDescription { flags, format, samples, load_op, store_op,
            stencil_load_op, stencil_store_op, initial_layout, final_layout }
        AttachmentReference = AttachmentReference { attachment, layout }
        SubpassDescription = SubpassDescription { flags, bind_point: pipeline_bind_point,
            input_count: input_attachment_count, inputs: p_input_attachments,
            color_count: color_attachment_count, colors: p_color_attachments,
            resolves: p_resolve_attachments, depth_stencil: p_depth_stencil_attachment,
            preserve_count: preserve_attachment_count, preserves: p_preserve_attachments }
        SubpassDependency = SubpassDependency { src_subpass, dst_subpass, src_stage_mask,
            dst_stage_mask, src_access_mask, dst_access_mask, dependency_flags }
        VertexBinding = VertexInputBindingDescription { binding, stride, input_rate }
        VertexAttribute = VertexInputAttributeDescription { location, binding, format, offset }
        ColorBlendAttachment = PipelineColorBlendAttachmentState { blend_enable,
            src_color_blend: src_color_blend_factor, dst_color_blend: dst_color_blend_factor,
            color_blend_op, src_alpha_blend: src_alpha_blend_factor,
            dst_alpha_blend: dst_alpha_blend_factor, alpha_blend_op, color_write_mask }
        PushConstantRange = PushConstantRange { stage_flags, offset, size }
        MemoryRequirements = MemoryRequirements { size, alignment, memory_type_bits }
        FormatProperties = FormatProperties { linear_tiling_features, optimal_tiling_features,
            buffer_features }
        MemoryType = MemoryType { property_flags, heap_index }
        MemoryHeap = MemoryHeap { size, flags }
        MemoryProperties = PhysicalDeviceMemoryProperties { type_count: memory_type_count,
            types: memory_types, heap_count: memory_heap_count, heaps: memory_heaps }
        Viewport = Viewport { x, y, width, height, min_depth, max_depth }
        Rect2d = Rect2D { offset, extent }
        Extent3d = Extent3D { width, height, depth }
        Offset3d = Offset3D { x, y, z }
        SubresourceRange = ImageSubresourceRange { aspect_mask, base_mip_level, level_count,
            base_array_layer, layer_count }
        SubresourceLayers = ImageSubresourceLayers { aspect_mask, mip_level, base_array_layer,
            layer_count }
        BufferImageCopy = BufferImageCopy { buffer_offset, buffer_row_length, buffer_image_height,
            image_subresource, image_offset, image_extent }
        DescriptorSetLayoutBinding = DescriptorSetLayoutBinding { binding, descriptor_type,
            descriptor_count, stage_flags, immutable_samplers: p_immutable_samplers }
        DescriptorPoolSize = DescriptorPoolSize { descriptor_type: ty, descriptor_count }
        DescriptorImageInfo = DescriptorImageInfo { sampler, image_view, image_layout }
    };
    tagged.into_iter().chain(plain).collect()
}

/// The size of what a function returns and of each of its parameters.
trait Signature {
    fn sizes() -> Vec<usize>;
}

macro_rules! signatures {
    ($(($($p:ident)*))*) => {
        $(
            impl<R, $($p),*> Signature for unsafe extern "C" fn($($p),*) -> R {
                fn sizes() -> Vec<usize> { vec![size_of::<R>(), $(size_of::<$p>()),*] }
            }
            impl<R, $($p),*> Signature for unsafe extern "system" fn($($p),*) -> R {
                fn sizes() -> Vec<usize> { vec![size_of::<R>(), $(size_of::<$p>()),*] }
            }
        )*
    };
}

signatures! {
    (A) (A B) (A B C) (A B C D) (A B C D E) (A B C D E F)
    (A B C D E F G H) (A B C D E F G H I J)
}

/// Never calls it, so no test needs the library of Vulkan.
fn sizes<I, S: Signature>(_: impl FnOnce(I) -> S) -> Vec<usize> {
    S::sizes()
}

macro_rules! pointer {
    ($abi:literal ($($p:tt)*)) => { unsafe extern $abi fn($($p),*) -> _ };
}

/// The functions by how many parameters they have: another number does not
/// compile.
macro_rules! functions {
    ($($p:tt $($ours:ident = $theirs:ident)*;)*) => {
        [$($((
            (stringify!($ours), stringify!($theirs)),
            sizes(|()| $ours as pointer!("C" $p)),
            sizes(|it: vk::$theirs| it as pointer!("system" $p)),
        )),*),*]
    };
}

/// All but `create_surface`, which has a type for each platform.
macro_rules! extensions {
    ($($p:tt $($ours:ident = $theirs:ident)*;)*) => {{
        let _ = |it: Extensions| { let Extensions { create_surface: _, $($($ours: _),*),* } = it; };
        [$($((
            (stringify!($ours), stringify!($theirs)),
            sizes(|it: Extensions| it.$ours as pointer!("C" $p)),
            sizes(|it: vk::$theirs| it as pointer!("system" $p)),
        )),*),*]
    }};
}

/// Its name here and in `ash`, and the sizes of both.
type Function = ((&'static str, &'static str), Vec<usize>, Vec<usize>);

#[rustfmt::skip]
fn linked_functions() -> Vec<Function> {
    functions! {
        (_) vkEndCommandBuffer=PFN_vkEndCommandBuffer vkCmdEndRenderPass=PFN_vkCmdEndRenderPass
            vkDeviceWaitIdle=PFN_vkDeviceWaitIdle;
        (_ _) vkDestroyInstance=PFN_vkDestroyInstance
            vkGetPhysicalDeviceProperties=PFN_vkGetPhysicalDeviceProperties
            vkGetPhysicalDeviceMemoryProperties=PFN_vkGetPhysicalDeviceMemoryProperties
            vkDestroyDevice=PFN_vkDestroyDevice vkGetDeviceProcAddr=PFN_vkGetDeviceProcAddr
            vkGetInstanceProcAddr=PFN_vkGetInstanceProcAddr vkUnmapMemory=PFN_vkUnmapMemory
            vkResetCommandBuffer=PFN_vkResetCommandBuffer
            vkBeginCommandBuffer=PFN_vkBeginCommandBuffer;
        (_ _ _) vkCreateInstance=PFN_vkCreateInstance
            vkEnumeratePhysicalDevices=PFN_vkEnumeratePhysicalDevices
            vkGetPhysicalDeviceQueueFamilyProperties=PFN_vkGetPhysicalDeviceQueueFamilyProperties
            vkDestroyQueryPool=PFN_vkDestroyQueryPool
            vkGetPhysicalDeviceFormatProperties=PFN_vkGetPhysicalDeviceFormatProperties
            vkDestroyImageView=PFN_vkDestroyImageView vkDestroyRenderPass=PFN_vkDestroyRenderPass
            vkDestroyFramebuffer=PFN_vkDestroyFramebuffer
            vkDestroyShaderModule=PFN_vkDestroyShaderModule
            vkDestroyPipelineLayout=PFN_vkDestroyPipelineLayout
            vkDestroyPipelineCache=PFN_vkDestroyPipelineCache
            vkDestroyPipeline=PFN_vkDestroyPipeline vkDestroyBuffer=PFN_vkDestroyBuffer
            vkGetBufferMemoryRequirements=PFN_vkGetBufferMemoryRequirements
            vkFreeMemory=PFN_vkFreeMemory vkDestroyCommandPool=PFN_vkDestroyCommandPool
            vkAllocateCommandBuffers=PFN_vkAllocateCommandBuffers
            vkCmdBindPipeline=PFN_vkCmdBindPipeline vkCmdBeginRenderPass=PFN_vkCmdBeginRenderPass
            vkDestroySemaphore=PFN_vkDestroySemaphore vkDestroyFence=PFN_vkDestroyFence
            vkResetFences=PFN_vkResetFences vkDestroyImage=PFN_vkDestroyImage
            vkGetImageMemoryRequirements=PFN_vkGetImageMemoryRequirements
            vkDestroySampler=PFN_vkDestroySampler
            vkDestroyDescriptorSetLayout=PFN_vkDestroyDescriptorSetLayout
            vkDestroyDescriptorPool=PFN_vkDestroyDescriptorPool
            vkAllocateDescriptorSets=PFN_vkAllocateDescriptorSets;
        (_ _ _ _) vkCreateQueryPool=PFN_vkCreateQueryPool
            vkCmdResetQueryPool=PFN_vkCmdResetQueryPool vkCmdWriteTimestamp=PFN_vkCmdWriteTimestamp
            vkCreateDevice=PFN_vkCreateDevice vkGetDeviceQueue=PFN_vkGetDeviceQueue
            vkCreateImageView=PFN_vkCreateImageView vkCreateRenderPass=PFN_vkCreateRenderPass
            vkCreateFramebuffer=PFN_vkCreateFramebuffer
            vkCreateShaderModule=PFN_vkCreateShaderModule
            vkCreatePipelineLayout=PFN_vkCreatePipelineLayout
            vkCreatePipelineCache=PFN_vkCreatePipelineCache vkCreateBuffer=PFN_vkCreateBuffer
            vkAllocateMemory=PFN_vkAllocateMemory vkBindBufferMemory=PFN_vkBindBufferMemory
            vkCreateCommandPool=PFN_vkCreateCommandPool vkCmdSetViewport=PFN_vkCmdSetViewport
            vkCmdSetScissor=PFN_vkCmdSetScissor vkQueueSubmit=PFN_vkQueueSubmit
            vkCreateSemaphore=PFN_vkCreateSemaphore vkCreateFence=PFN_vkCreateFence
            vkCreateImage=PFN_vkCreateImage vkBindImageMemory=PFN_vkBindImageMemory
            vkCreateSampler=PFN_vkCreateSampler
            vkCreateDescriptorSetLayout=PFN_vkCreateDescriptorSetLayout
            vkCreateDescriptorPool=PFN_vkCreateDescriptorPool
            vkFreeDescriptorSets=PFN_vkFreeDescriptorSets
            vkCmdBindIndexBuffer=PFN_vkCmdBindIndexBuffer;
        (_ _ _ _ _) vkCmdBindVertexBuffers=PFN_vkCmdBindVertexBuffers vkCmdDraw=PFN_vkCmdDraw
            vkWaitForFences=PFN_vkWaitForFences vkUpdateDescriptorSets=PFN_vkUpdateDescriptorSets;
        (_ _ _ _ _ _) vkCreateGraphicsPipelines=PFN_vkCreateGraphicsPipelines
            vkMapMemory=PFN_vkMapMemory vkCmdCopyBufferToImage=PFN_vkCmdCopyBufferToImage
            vkCmdPushConstants=PFN_vkCmdPushConstants vkCmdDrawIndexed=PFN_vkCmdDrawIndexed;
        (_ _ _ _ _ _ _ _) vkGetQueryPoolResults=PFN_vkGetQueryPoolResults
            vkCmdBindDescriptorSets=PFN_vkCmdBindDescriptorSets;
        (_ _ _ _ _ _ _ _ _ _) vkCmdPipelineBarrier=PFN_vkCmdPipelineBarrier;
    }.into()
}

#[rustfmt::skip]
fn loaded_functions() -> Vec<Function> {
    extensions! {
        (_ _ _) destroy_swapchain=PFN_vkDestroySwapchainKHR destroy_surface=PFN_vkDestroySurfaceKHR
            surface_capabilities=PFN_vkGetPhysicalDeviceSurfaceCapabilitiesKHR;
        (_ _) queue_present=PFN_vkQueuePresentKHR;
        (_ _ _ _) surface_support=PFN_vkGetPhysicalDeviceSurfaceSupportKHR
            surface_formats=PFN_vkGetPhysicalDeviceSurfaceFormatsKHR
            surface_present_modes=PFN_vkGetPhysicalDeviceSurfacePresentModesKHR
            create_swapchain=PFN_vkCreateSwapchainKHR
            get_swapchain_images=PFN_vkGetSwapchainImagesKHR;
        (_ _ _ _ _ _) acquire_next_image=PFN_vkAcquireNextImageKHR;
    }.into()
}

macro_rules! surfaces {
    ($($platform:ident = $theirs:ident;)*) => {
        vec![$((
            ($platform::CREATE, stringify!($theirs)),
            sizes(|it: $platform::Create| it as pointer!("C" (_ _ _ _))),
            sizes(|it: vk::$theirs| it as pointer!("system" (_ _ _ _))),
        )),*]
    };
}

fn surface_functions() -> Vec<Function> {
    surfaces! {
        android = PFN_vkCreateAndroidSurfaceKHR;
        metal = PFN_vkCreateMetalSurfaceEXT;
    }
}

/// The values that a constant or the field of a struct has in the sources.
type Number = (&'static str, Vec<Vec<i64>>);

macro_rules! numbers {
    ($($name:literal $([$($($of:ident::$value:ident)|+),+])or+;)*) => {
        vec![$(($name, vec![$(vec![$(0 $(| i64::from(vk::$of::$value.as_raw()))+),+]),+])),*]
    };
}

#[rustfmt::skip]
fn numbers() -> Vec<Number> {
    numbers! {
        "OK" [Result::SUCCESS];
        "FIFO" [PresentModeKHR::FIFO];
        "UNDEFINED" [Format::UNDEFINED];
        "SRGB_NONLINEAR" [ColorSpaceKHR::SRGB_NONLINEAR];
        "B8_UNORM" [Format::B8G8R8A8_UNORM];
        "BYTES_4" [Format::R8G8B8A8_UNORM];
        "FLOATS_3" [Format::R32G32B32_SFLOAT];
        "FLOATS_4" [Format::R32G32B32A32_SFLOAT];
        "DEPTH_FORMATS" [Format::D32_SFLOAT, Format::X8_D24_UNORM_PACK32];
        "TEXTURE_COMPONENTS" [ComponentSwizzle::IDENTITY, ComponentSwizzle::IDENTITY,
            ComponentSwizzle::IDENTITY, ComponentSwizzle::IDENTITY];
        "INCOMPLETE" [Result::INCOMPLETE];
        "GRAPHICS_QUEUE" [QueueFlags::GRAPHICS];
        "SAMPLED_FEATURE" [FormatFeatureFlags::SAMPLED_IMAGE];
        "COLOR_ASPECT" [ImageAspectFlags::COLOR];
        "DEPTH_ASPECT" [ImageAspectFlags::DEPTH];
        "COMPOSITE_ALPHAS" [CompositeAlphaFlagsKHR::OPAQUE, CompositeAlphaFlagsKHR::PRE_MULTIPLIED,
            CompositeAlphaFlagsKHR::POST_MULTIPLIED, CompositeAlphaFlagsKHR::INHERIT];
        "VIEWPORT_AND_SCISSOR" [DynamicState::VIEWPORT, DynamicState::SCISSOR];
        "STAGE_VERTEX" [ShaderStageFlags::VERTEX];
        "STAGE_FRAGMENT" [ShaderStageFlags::FRAGMENT];
        "USAGE_COLOR_ATTACHMENT" [ImageUsageFlags::COLOR_ATTACHMENT];
        "USAGE_VERTEX_BUFFER" [BufferUsageFlags::VERTEX_BUFFER];
        "INDEX_AND_VERTEX" [BufferUsageFlags::INDEX_BUFFER | BufferUsageFlags::VERTEX_BUFFER];
        "TRANSFER_SOURCE" [BufferUsageFlags::TRANSFER_SRC];
        "VISIBLE_AND_COHERENT"
            [MemoryPropertyFlags::HOST_VISIBLE | MemoryPropertyFlags::HOST_COHERENT];
        "LAZILY_ALLOCATED" [MemoryPropertyFlags::LAZILY_ALLOCATED];
        "DEVICE_LOCAL" [MemoryPropertyFlags::DEVICE_LOCAL];
        "DEPTH_ATTACHMENT_FEATURE" [FormatFeatureFlags::DEPTH_STENCIL_ATTACHMENT];
        "DEPTH_AND_TRANSIENT"
            [ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT | ImageUsageFlags::TRANSIENT_ATTACHMENT];
        "INDEX_16" [IndexType::UINT16];
        "COLOR_OUTPUT" [PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT];
        "EARLY_DEPTH" [PipelineStageFlags::EARLY_FRAGMENT_TESTS];
        "LATE_DEPTH" [PipelineStageFlags::LATE_FRAGMENT_TESTS];
        "BOTTOM" [PipelineStageFlags::BOTTOM_OF_PIPE];
        "COLOR_WRITE" [AccessFlags::COLOR_ATTACHMENT_WRITE];
        "DEPTH_READ" [AccessFlags::DEPTH_STENCIL_ATTACHMENT_READ];
        "DEPTH_WRITE" [AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE];
        "BITS_64" [QueryResultFlags::TYPE_64];
        "WRITTEN" [AccessFlags::TRANSFER_WRITE, ImageLayout::TRANSFER_DST_OPTIMAL,
            PipelineStageFlags::TRANSFER];
        "SAMPLED" [AccessFlags::SHADER_READ, ImageLayout::SHADER_READ_ONLY_OPTIMAL,
            PipelineStageFlags::FRAGMENT_SHADER];

        "AttachmentDescription.samples" [SampleCountFlags::TYPE_1];
        "AttachmentDescription.load_op" [AttachmentLoadOp::CLEAR];
        "AttachmentDescription.store_op" [AttachmentStoreOp::STORE];
        "AttachmentDescription.stencil_load_op" [AttachmentLoadOp::DONT_CARE];
        "AttachmentDescription.stencil_store_op" [AttachmentStoreOp::DONT_CARE];
        "AttachmentDescription.initial_layout" [ImageLayout::UNDEFINED];
        "AttachmentDescription.final_layout" [ImageLayout::PRESENT_SRC_KHR];
        "AttachmentReference.layout" [ImageLayout::COLOR_ATTACHMENT_OPTIMAL]
            or [ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL];
        "BufferCreateInfo.usage" [BufferUsageFlags::TRANSFER_SRC];
        "BufferCreateInfo.sharing_mode" [SharingMode::EXCLUSIVE];
        "ColorBlendState.logic_op" [LogicOp::CLEAR];
        "ColorBlendAttachment.src_color_blend" [BlendFactor::SRC_ALPHA];
        "ColorBlendAttachment.dst_color_blend" [BlendFactor::ONE_MINUS_SRC_ALPHA];
        "ColorBlendAttachment.color_blend_op" [BlendOp::ADD];
        "ColorBlendAttachment.src_alpha_blend" [BlendFactor::SRC_ALPHA];
        "ColorBlendAttachment.dst_alpha_blend" [BlendFactor::ONE_MINUS_SRC_ALPHA];
        "ColorBlendAttachment.alpha_blend_op" [BlendOp::ADD];
        "ColorBlendAttachment.color_write_mask" [ColorComponentFlags::RGBA];
        "CommandBufferAllocateInfo.level" [CommandBufferLevel::PRIMARY];
        "CommandPoolCreateInfo.flags" [CommandPoolCreateFlags::RESET_COMMAND_BUFFER];
        "DepthState.compare" [CompareOp::LESS];
        "DescriptorImageInfo.image_layout" [ImageLayout::SHADER_READ_ONLY_OPTIMAL];
        "DescriptorPoolCreateInfo.flags" [DescriptorPoolCreateFlags::FREE_DESCRIPTOR_SET];
        "DescriptorPoolSize.descriptor_type" [DescriptorType::COMBINED_IMAGE_SAMPLER];
        "DescriptorSetLayoutBinding.descriptor_type" [DescriptorType::COMBINED_IMAGE_SAMPLER];
        "FenceCreateInfo.flags" [FenceCreateFlags::SIGNALED];
        "ImageCreateInfo.image_type" [ImageType::TYPE_2D];
        "TEXTURE_FORMAT" [Format::B8G8R8A8_UNORM];
        "ImageCreateInfo.samples" [SampleCountFlags::TYPE_1];
        "ImageCreateInfo.tiling" [ImageTiling::OPTIMAL];
        "ImageCreateInfo.usage" [ImageUsageFlags::TRANSFER_DST | ImageUsageFlags::SAMPLED];
        "ImageCreateInfo.sharing_mode" [SharingMode::EXCLUSIVE];
        "ImageCreateInfo.initial_layout" [ImageLayout::UNDEFINED];
        "ImageMemoryBarrier.src_access_mask" [AccessFlags::NONE] or [AccessFlags::TRANSFER_WRITE];
        "ImageMemoryBarrier.dst_access_mask" [AccessFlags::TRANSFER_WRITE]
            or [AccessFlags::SHADER_READ];
        "ImageMemoryBarrier.old_layout" [ImageLayout::UNDEFINED]
            or [ImageLayout::TRANSFER_DST_OPTIMAL];
        "ImageMemoryBarrier.new_layout" [ImageLayout::TRANSFER_DST_OPTIMAL]
            or [ImageLayout::SHADER_READ_ONLY_OPTIMAL];
        "ImageViewCreateInfo.view_type" [ImageViewType::TYPE_2D];
        "InputAssemblyState.topology" [PrimitiveTopology::TRIANGLE_LIST];
        "MultisampleState.samples" [SampleCountFlags::TYPE_1];
        "PipelineSpec.cull_mode" [CullModeFlags::NONE] or [CullModeFlags::BACK];
        "QueryPoolCreateInfo.kind" [QueryType::TIMESTAMP];
        "RasterizationState.polygon_mode" [PolygonMode::FILL];
        "RasterizationState.front_face" [FrontFace::COUNTER_CLOCKWISE];
        "SamplerCreateInfo.mag_filter" [Filter::NEAREST];
        "SamplerCreateInfo.min_filter" [Filter::NEAREST];
        "SamplerCreateInfo.mipmap_mode" [SamplerMipmapMode::NEAREST];
        "SamplerCreateInfo.address_mode_u" [SamplerAddressMode::CLAMP_TO_EDGE];
        "SamplerCreateInfo.address_mode_v" [SamplerAddressMode::CLAMP_TO_EDGE];
        "SamplerCreateInfo.address_mode_w" [SamplerAddressMode::CLAMP_TO_EDGE];
        "SamplerCreateInfo.compare_op" [CompareOp::NEVER];
        "SamplerCreateInfo.border_color" [BorderColor::FLOAT_TRANSPARENT_BLACK];
        "SubpassDependency.src_access_mask" [AccessFlags::NONE];
        "SubpassDependency.src_stage_mask" [PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT];
        "SubpassDependency.dst_stage_mask" [PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT];
        "SubpassDependency.dst_access_mask" [AccessFlags::COLOR_ATTACHMENT_WRITE];
        "SubpassDescription.bind_point" [PipelineBindPoint::GRAPHICS];
        "SurfaceFormat.format" [Format::UNDEFINED];
        "SurfaceFormat.color_space" [ColorSpaceKHR::SRGB_NONLINEAR];
        "SwapchainCreateInfo.sharing_mode" [SharingMode::EXCLUSIVE];
        "VertexBinding.input_rate" [VertexInputRate::VERTEX] or [VertexInputRate::INSTANCE];
        "WriteDescriptorSet.descriptor_type" [DescriptorType::COMBINED_IMAGE_SAMPLER];
    }
}

/// `0x2 | 0x4`, or some of them in brackets. `None` for anything else.
fn read(value: &str) -> Option<Vec<i64>> {
    let one = |number: &str| {
        if number.trim() == "u32::MAX" {
            return Some(u32::MAX.into());
        }
        let number = number.trim().replace('_', "");
        match number.strip_prefix("0x") {
            Some(digits) => i64::from_str_radix(digits, 16).ok(),
            None => number.parse().ok(),
        }
    };
    value
        .trim_matches(['(', ')', '[', ']'])
        .split(',')
        .map(|all| all.split('|').try_fold(0, |sum, it| Some(sum | one(it)?)))
        .collect()
}

/// The numbers of the sources, by `CONSTANT` or `Struct.field`, as `cargo fmt`
/// leaves them.
fn written() -> Vec<(String, Vec<i64>)> {
    let mut found = Vec::new();
    for (_, source) in SOURCES {
        let mut blocks: Vec<&str> = Vec::new();
        for line in source.lines().map(str::trim) {
            if line.starts_with('}') {
                blocks.pop();
            }
            let line = ["pub(crate) ", "pub(super) "]
                .iter()
                .find_map(|public| line.strip_prefix(public))
                .unwrap_or(line);
            let constant = line.strip_prefix("const ").and_then(|line| {
                let (name, value) = line.strip_suffix(';')?.split_once(" = ")?;
                Some((name.split(':').next()?.to_owned(), value))
            });
            let field = || {
                let (name, value) = line.strip_suffix(',')?.split_once(": ")?;
                Some((format!("{}.{name}", blocks.last()?), value))
            };
            if let Some((name, value)) = constant.or_else(field)
                && let Some(value) = read(value)
            {
                found.push((name, value));
            }
            if let Some(head) = line.strip_suffix('{') {
                blocks.push(head.trim_end().rsplit([' ', '(', '[']).next().unwrap_or(""));
            }
        }
    }
    found
}

fn assert_none(wrong: &[String]) {
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn structs_are_as_in_the_registry() {
    let structs = all_structs();
    let mut wrong = Vec::new();
    for it in &structs {
        let [ours, theirs] = it.whole;
        if ours != theirs {
            wrong.push(format!(
                "{}: (size, align) {ours:?}, not {theirs:?}",
                it.name
            ));
        }
        for (field, ours, theirs) in &it.fields {
            if ours != theirs {
                let name = it.name;
                wrong.push(format!(
                    "{name}.{field}: (offset, size) {ours:?}, not {theirs:?}"
                ));
            }
        }
    }
    assert_none(&wrong);
    // A union, and one of which a single field is read.
    assert_eq!(size_of::<ClearValue>(), size_of::<vk::ClearValue>());
    type Properties = vk::PhysicalDeviceProperties;
    assert_eq!(size_of::<DeviceProperties>(), size_of::<Properties>());
    assert_eq!(align_of::<DeviceProperties>(), align_of::<Properties>());
    for (ours, theirs) in [
        (
            offset_of!(DeviceProperties, api),
            offset_of!(Properties, api_version),
        ),
        (
            offset_of!(DeviceProperties, driver),
            offset_of!(Properties, driver_version),
        ),
        (
            offset_of!(DeviceProperties, vendor),
            offset_of!(Properties, vendor_id),
        ),
        (
            offset_of!(DeviceProperties, name),
            offset_of!(Properties, device_name),
        ),
        (
            offset_of!(DeviceProperties, tick),
            offset_of!(Properties, limits.timestamp_period),
        ),
    ] {
        assert_eq!(ours, theirs);
    }

    let mut declared = BTreeSet::new();
    for (_, source) in SOURCES {
        for block in source.split("#[repr(C").skip(1) {
            let name = block.split("struct ").nth(1).unwrap_or("");
            declared.extend(name.split([' ', '<']).next());
        }
    }
    let known = structs.iter().map(|it| it.name);
    // The last one is of `scene.vert`.
    let known = known.chain(["ClearValue", "DeviceProperties", "PushedView"]);
    assert_eq!(declared, known.collect());
}

#[test]
fn functions_are_as_in_the_registry() {
    let linked = linked_functions();
    let surfaces = surface_functions();
    let mut wrong = Vec::new();
    let loaded = loaded_functions();
    for ((name, _), ours, theirs) in linked.iter().chain(&surfaces).chain(&loaded) {
        if ours != theirs {
            wrong.push(format!("{name}: sizes {ours:?}, not {theirs:?}"));
        }
    }
    for ((ours, theirs), ..) in linked.iter().chain(&surfaces) {
        if theirs.strip_prefix("PFN_") != Some(ours) {
            wrong.push(format!("{ours} is compared with {theirs}"));
        }
    }
    // As in `field: proc(device, b"vkName\0")?`.
    let loads = SOURCES[0].1.split("Some(Extensions {").nth(1).unwrap_or("");
    for ((field, theirs), ..) in &loaded {
        let load = loads.split(&format!(" {field}: ")).nth(1).unwrap_or("");
        let name = load.split(['"', '\\']).nth(1);
        if name != theirs.strip_prefix("PFN_") {
            wrong.push(format!(
                "{field} loads {name:?} and is compared with {theirs}"
            ));
        }
    }
    assert_none(&wrong);

    let lines = SOURCES.iter().flat_map(|source| source.1.lines());
    let declared = lines.filter_map(|line| {
        let (before, rest) = line.split_once("fn vk")?;
        let name = rest.split('(').next()?;
        ["", "pub(super)"]
            .contains(&before.trim())
            .then(|| format!("vk{name}"))
    });
    let known = linked.iter().map(|it| it.0.0.to_owned());
    assert_eq!(declared.collect::<BTreeSet<_>>(), known.collect());
}

#[test]
fn extensions_are_as_in_the_registry() {
    assert_eq!(
        android::INSTANCE_EXTENSIONS,
        [vk::KHR_SURFACE_NAME, vk::KHR_ANDROID_SURFACE_NAME]
    );
    assert_eq!(android::DEVICE_EXTENSIONS, [vk::KHR_SWAPCHAIN_NAME]);
    assert_eq!(
        metal::INSTANCE_EXTENSIONS,
        [
            vk::KHR_SURFACE_NAME,
            vk::EXT_METAL_SURFACE_NAME,
            vk::KHR_GET_PHYSICAL_DEVICE_PROPERTIES2_NAME
        ]
    );
    assert_eq!(
        metal::DEVICE_EXTENSIONS,
        [vk::KHR_SWAPCHAIN_NAME, vk::KHR_PORTABILITY_SUBSET_NAME]
    );
}

/// The fields that hold a count, a size, an index, a place, a version or a yes
/// or no, which have no name in Vulkan, by how their names end.
#[rustfmt::skip]
const PLAIN: &[&str] = &[
    "count", "enable", "_layer", "layers", "_level", "levels", "offset", "binding",
    "_features",
    "WAIT_NS", "against", "alpha_to_coverage", "alpha_to_one", "attachment",
    "base_pipeline_index", "bounds_test", "buffer_image_height", "buffer_row_length",
    "clipped", "depth", "depth_clamp", "discard", "dst_array_element", "dst_subpass",
    "engine_version", "frames", "height", "initial_data_size", "primitive_restart",
    "push_constant_bytes", "sample_shading", "statistics", "stencil_test", "subpass",
    "timestamp_bits", "unnormalized_coordinates", "version", "width", "z",
];

#[test]
fn numbers_are_as_in_the_registry() {
    let tags = all_structs().into_iter().filter_map(|it| {
        let tag = vec![vec![it.tag?]];
        Some((format!("{}.s_type", it.name), tag))
    });
    let constants = [
        ("VULKAN_1_0", vk::API_VERSION_1_0),
        ("SubpassDependency.src_subpass", vk::SUBPASS_EXTERNAL),
        (
            "ImageMemoryBarrier.src_queue_family_index",
            vk::QUEUE_FAMILY_IGNORED,
        ),
        (
            "ImageMemoryBarrier.dst_queue_family_index",
            vk::QUEUE_FAMILY_IGNORED,
        ),
    ];
    let constants = constants.map(|(name, value)| (name, vec![vec![value.into()]]));
    let rows = numbers().into_iter().chain(constants);
    let rows = rows.map(|(name, wanted)| (name.to_owned(), wanted));
    let rows: BTreeMap<_, _> = rows.chain(tags).collect();
    let written = written();
    let mut wrong = Vec::new();
    for (name, value) in &written {
        let field = name.rsplit('.').next().unwrap_or("");
        match rows.get(name) {
            Some(wanted) if wanted.contains(value) => {}
            Some(wanted) => wrong.push(format!("{name}: {value:?}, not {wanted:?}")),
            None if PLAIN.iter().any(|end| field.ends_with(end))
                || (field.ends_with("flags") && value == &[0]) => {}
            None => wrong.push(format!("{name}: {value:?} has no row")),
        }
    }
    for (name, wanted) in &rows {
        for value in wanted {
            if !written.iter().any(|it| it.0 == *name && it.1 == *value) {
                wrong.push(format!("{name}: {value:?} is nowhere"));
            }
        }
    }
    assert_none(&wrong);
}

#[test]
fn all_the_sources_are_read() {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/src/renderer");
    let files = std::fs::read_dir(folder).expect("the folder of the renderer");
    let mut files: BTreeSet<_> = files
        .map(|file| {
            file.expect("a file")
                .file_name()
                .into_string()
                .expect("a name")
        })
        .collect();
    assert!(files.remove("declarations.rs"));
    files.insert("lib.rs".into());
    assert_eq!(files, SOURCES.map(|source| source.0.to_owned()).into());
}

#[test]
fn turns_are_as_in_the_registry() {
    for (transform, turn) in [
        (vk::SurfaceTransformFlagsKHR::IDENTITY, Turn::None),
        (vk::SurfaceTransformFlagsKHR::ROTATE_90, Turn::Quarter),
        (vk::SurfaceTransformFlagsKHR::ROTATE_180, Turn::Half),
        (
            vk::SurfaceTransformFlagsKHR::ROTATE_270,
            Turn::ThreeQuarters,
        ),
    ] {
        assert_eq!(Turn::of(transform.as_raw()), turn);
    }
}
