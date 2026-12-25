//! A frame as the words of its shapes: an operation and its numbers, a Float as
//! the bits of an `f32`.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::image::Image;

/// The most words a frame may take; `Native.java` has the same limit.
pub const MAX_WORDS: usize = 1 << 18;

pub const CLEAR: u32 = 1;
pub const RECT: u32 = 2;
pub const CIRCLE: u32 = 3;
pub const LINE: u32 = 4;
pub const POLYGON: u32 = 5;
pub const TEXT: u32 = 6;
pub const SPRITE: u32 = 7;
/// Widgets in place of shapes. Only Android writes it.
pub const TREE: u32 = 8;

/// The words, the images they name, and what a screen draws under the shapes
/// (`S`), if it has such a thing.
#[derive(Debug, Default, PartialEq)]
pub struct Frame<S = ()> {
    pub words: Vec<u32>,
    pub images: BTreeMap<u32, Arc<Image>>,
    pub scene: Option<S>,
}

impl<S> Frame<S> {
    pub fn clear(&mut self) {
        self.words.clear();
        self.images.clear();
        self.scene = None;
    }
}

impl<S: Default> From<Vec<u32>> for Frame<S> {
    fn from(words: Vec<u32>) -> Self {
        Self {
            words,
            ..Self::default()
        }
    }
}

pub fn number(x: f64) -> u32 {
    (x as f32).to_bits()
}

pub fn text(out: &mut Vec<u32>, place: [f64; 4], color: u32, text: &str) {
    out.push(TEXT);
    out.extend(place.map(number));
    out.push(color);
    string(out, text);
}

pub fn string(out: &mut Vec<u32>, text: &str) {
    out.push(text.len() as u32);
    out.extend(text.as_bytes().chunks(4).map(|chunk| {
        let mut word = [0; 4];
        word[..chunk.len()].copy_from_slice(chunk);
        u32::from_le_bytes(word)
    }));
}

pub fn clear(out: &mut Vec<u32>, color: u32) {
    out.clear();
    out.extend([CLEAR, color]);
}
