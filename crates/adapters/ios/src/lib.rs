//! The iOS adapter: the VM as a library that an app links (`app/main.m`).
//! `run` runs a program on its own thread, `window` is what that thread shares
//! with the renderer (`micro-vulkan`) and the touches, and `app` has the calls
//! from the app. Only Vulkan draws here: a frame that it refuses is not shown.

#![deny(unsafe_code)]

#[cfg(target_os = "ios")]
#[allow(unsafe_code)]
mod app;
pub mod run;
pub mod window;

#[global_allocator]
static ALLOCATOR: micro_hosted::heap::ThreadCounting = micro_hosted::heap::ThreadCounting;
