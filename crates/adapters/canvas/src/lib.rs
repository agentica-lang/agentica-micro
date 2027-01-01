//! `Canvas` (`canvas/src/canvas.agc`) on any screen: the host module
//! (`canvas`), the input that it gives (`event`) and the numbers of the fingers
//! in it (`fingers`), a `frame` as words, the `image`s and the `layer`s in it,
//! and what a GPU draws of it (`gpu`), with its texts (`letters`). Also `Scene`
//! (`boards/android/scene.agc`, `scene`), with its `mesh` format and the
//! arithmetic of `space`, and the table of `AndroidCanvas`. An adapter has the
//! screen and the renderer.

#![forbid(unsafe_code)]

pub mod android_canvas;
pub mod asset;
pub mod canvas;
pub mod event;
pub mod fingers;
pub mod frame;
pub mod gpu;
pub mod image;
pub mod layer;
pub mod letters;
pub mod mesh;
pub mod scene;
mod space;

/// The tests of `scene` count the heap of a program.
#[cfg(test)]
#[global_allocator]
static ALLOCATOR: micro_hosted::heap::ThreadCounting = micro_hosted::heap::ThreadCounting;
