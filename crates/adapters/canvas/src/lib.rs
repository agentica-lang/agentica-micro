//! `Canvas` (`canvas/src/canvas.agc`) on any screen: the host module
//! (`canvas`), the input that it gives (`event`) and the numbers of the fingers
//! in it (`fingers`), a `frame` as words, the `image`s and the `layer`s in it,
//! and what a GPU draws of it (`gpu`), with its texts (`letters`). An adapter
//! has the screen and the renderer.

#![forbid(unsafe_code)]

pub mod asset;
pub mod canvas;
pub mod event;
pub mod fingers;
pub mod frame;
pub mod gpu;
pub mod image;
pub mod layer;
pub mod letters;
