//! The Android app: the VM as a library the activity loads. `run` drives a
//! program on its own thread, `surface` is what it shares with the UI
//! thread and the screen of `Canvas` (`micro-canvas`), `android_canvas` the
//! `AndroidCanvas` host module, `sound` the `Sound` one, `gamepad` the `Gamepad`
//! one, and `jni` the calls from Java. `Store` and `Phone` are of `micro-hosted`,
//! `Scene` of `micro-canvas` and the renderer of `micro-vulkan`.

#![deny(unsafe_code)]

mod android_canvas;
#[cfg(test)]
mod extras;
mod gamepad;
#[allow(unsafe_code)]
mod jni;
mod net;
#[cfg(feature = "profile")]
mod profile;
mod run;
mod sound;
#[cfg(test)]
mod store;
mod surface;
mod tree;
#[cfg(test)]
mod ui_tests;

use micro_canvas::{canvas, frame, image, letters};

#[global_allocator]
static ALLOCATOR: micro_hosted::heap::ThreadCounting = micro_hosted::heap::ThreadCounting;
