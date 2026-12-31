//! The surface of a `CAMetalLayer`, for MoltenVK. The app links it with no
//! loader of Vulkan, so `VK_KHR_portability_enumeration`, which is of the
//! loader, is not asked for: MoltenVK does not have it and would refuse.

use std::ffi::{CStr, c_void};

use super::{Handle, Result};

/// `VK_KHR_portability_subset` needs the last one in Vulkan 1.0.
pub(super) const INSTANCE_EXTENSIONS: [&CStr; 3] = [
    c"VK_KHR_surface",
    c"VK_EXT_metal_surface",
    c"VK_KHR_get_physical_device_properties2",
];
/// A device that has the second one must be made with it.
pub(super) const DEVICE_EXTENSIONS: [&CStr; 2] =
    [c"VK_KHR_swapchain", c"VK_KHR_portability_subset"];
pub(super) const CREATE: &str = "vkCreateMetalSurfaceEXT";

pub(super) type Create = unsafe extern "C" fn(
    instance: Handle,
    info: *const MetalSurfaceCreateInfo,
    alloc: *const c_void,
    surface: *mut Handle,
) -> Result;

#[repr(C)]
pub(super) struct MetalSurfaceCreateInfo {
    pub(super) s_type: i32,
    pub(super) next: *const c_void,
    pub(super) flags: u32,
    pub(super) layer: Handle,
}

pub(super) fn create_info(layer: Handle) -> MetalSurfaceCreateInfo {
    MetalSurfaceCreateInfo {
        s_type: 1000217000,
        next: std::ptr::null(),
        flags: 0,
        layer,
    }
}
