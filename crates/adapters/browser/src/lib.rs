//! The browser adapter: the VM as a WebAssembly module that a page loads.
//! `turns` runs a program for a slice of time and says when to go on, as a
//! page cannot block; `window` is the screen of `Canvas`, `painter` what the page
//! draws of a frame, and `store` and `sound` have the calls that wait for the page;
//! `page` is what the page and the module call of each other (`page/micro.js` has
//! the other side), and `workers` the same for `Link`.

#![deny(unsafe_code)]

#[cfg(target_family = "wasm")]
#[allow(unsafe_code)]
mod page;
pub mod painter;
pub mod sound;
pub mod store;
pub mod turns;
pub mod window;
#[cfg(target_family = "wasm")]
#[allow(unsafe_code)]
mod workers;

#[cfg(target_family = "wasm")]
#[global_allocator]
static ALLOCATOR: micro_hosted::heap::ThreadCounting = micro_hosted::heap::ThreadCounting;
