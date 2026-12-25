//! The drawings of `Canvas` (`canvas/src/canvas.agc`) on any screen: a `frame`
//! as words, the `image`s and the `layer`s in it, and what a GPU draws of it
//! (`gpu`), with its texts (`letters`). An adapter has the renderer.

#![forbid(unsafe_code)]

pub mod frame;
pub mod gpu;
pub mod image;
pub mod layer;
pub mod letters;
