//! The iOS adapter: the VM as a library that an app links (`app/main.m`).
//! `run` runs each VM of a program on its own thread, `window` is what they share
//! with the renderer (`micro-vulkan`) and the touches, `letters` has the numbers
//! of the texts, `pictures` finds the PNGs of `Canvas.load`, `store` has the files
//! of `Store`, `phone` the links that `Phone` opens, `sound` the files of `Sound`,
//! and `app` the calls between the app and this. Only Vulkan draws here: what it
//! cannot draw is left out, and a frame that it refuses is not shown.

#![deny(unsafe_code)]

#[cfg(target_os = "ios")]
#[allow(unsafe_code)]
mod app;
pub mod letters;
pub mod phone;
pub mod pictures;
pub mod run;
pub mod sound;
pub mod store;
pub mod window;

#[global_allocator]
static ALLOCATOR: micro_hosted::heap::ThreadCounting = micro_hosted::heap::ThreadCounting;
