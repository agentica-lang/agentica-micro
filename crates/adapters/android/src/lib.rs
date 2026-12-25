//! The Android app: the VM as a library the activity loads. `run` drives a
//! program on its own thread, `surface` is what it shares with the UI
//! thread, `canvas` the `Canvas` host module
//! (its frames and layers are of `micro-canvas`), `store` the `Store` one,
//! `sound` the `Sound` one, `scene` the `Scene` one with its `mesh` format and
//! the arithmetic of `space`, `vulkan` the renderer, and `jni` the calls from
//! Java.

#![deny(unsafe_code)]

mod canvas;
mod extras;
#[allow(unsafe_code)]
mod jni;
mod mesh;
mod net;
#[cfg(feature = "profile")]
mod profile;
mod run;
mod scene;
mod sound;
mod space;
mod store;
mod surface;
mod tree;
#[cfg(test)]
mod ui_tests;
mod vulkan;

use micro_canvas::{gpu, image, layer, letters};

#[global_allocator]
static ALLOCATOR: micro_hosted::heap::ThreadCounting = micro_hosted::heap::ThreadCounting;
