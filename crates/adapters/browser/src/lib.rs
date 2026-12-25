//! The browser adapter: the VM as a WebAssembly module that a page loads.
//! `turns` runs a program for a slice of time and says when to go on, as a
//! page cannot block; `window` is the screen of `Canvas` and `painter` what the
//! page draws of a frame; `page` is what the page and the module call of each other
//! (`page/micro.js` has the other side).

#![deny(unsafe_code)]

pub mod fingers;
#[cfg(target_family = "wasm")]
#[allow(unsafe_code)]
mod page;
pub mod painter;
pub mod turns;
pub mod window;

#[cfg(target_family = "wasm")]
#[global_allocator]
static ALLOCATOR: micro_hosted::heap::Counting = micro_hosted::heap::Counting;
