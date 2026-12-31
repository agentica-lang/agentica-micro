//! The surface of an `ANativeWindow`.

use std::ffi::{CStr, c_void};

use super::{Handle, Result};

pub(super) const INSTANCE_EXTENSIONS: [&CStr; 2] = [c"VK_KHR_surface", c"VK_KHR_android_surface"];
pub(super) const DEVICE_EXTENSIONS: [&CStr; 1] = [c"VK_KHR_swapchain"];
pub(super) const CREATE: &str = "vkCreateAndroidSurfaceKHR";

pub(super) type Create = unsafe extern "C" fn(
    instance: Handle,
    info: *const AndroidSurfaceCreateInfo,
    alloc: *const c_void,
    surface: *mut Handle,
) -> Result;

#[repr(C)]
pub(super) struct AndroidSurfaceCreateInfo {
    pub(super) s_type: i32,
    pub(super) next: *const c_void,
    pub(super) flags: u32,
    pub(super) window: Handle,
}

pub(super) fn create_info(window: Handle) -> AndroidSurfaceCreateInfo {
    AndroidSurfaceCreateInfo {
        s_type: 1000008000,
        next: std::ptr::null(),
        flags: 0,
        window,
    }
}
