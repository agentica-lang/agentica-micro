//! A drawing that is recorded once (`Canvas.record`, `Canvas.keep`) and drawn
//! many times with an offset and a scale. It is a copy of the words of its
//! shapes, so the painters know nothing of layers.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::canvas::{CIRCLE, LINE, MAX_WORDS, POLYGON, RECT, SPRITE, TEXT};
use crate::image::Image;
use crate::surface::Frame;

/// The most words of all the layers of a run.
pub const MAX_LAYER_WORDS: usize = 1 << 18;

/// What a layer takes besides its words, so many empty ones are refused too.
const FIXED: usize = 64;

pub struct Layer {
    words: Vec<u32>,
    images: BTreeMap<u32, Arc<Image>>,
}

impl Layer {
    /// `drawn` has shapes only.
    pub fn new(mut drawn: Frame) -> Self {
        drawn.words.shrink_to_fit();
        Self {
            words: drawn.words,
            images: drawn.images,
        }
    }

    pub fn words(&self) -> usize {
        self.words.len() + FIXED
    }

    /// Adds the shapes that show on a screen of this size, or all with `None`.
    /// `false`, and nothing added, when they do not fit in the frame.
    pub fn draw(&self, out: &mut Frame, place: Place) -> bool {
        let start = out.words.len();
        let mut rest = self.words.as_slice();
        while !rest.is_empty() {
            let (shape, after) = rest.split_at(length(rest));
            rest = after;
            place.add(shape, &mut out.words);
            if out.words.len() > MAX_WORDS {
                out.words.truncate(start);
                return false;
            }
        }
        if out.words.len() > start {
            for (id, image) in &self.images {
                out.images.entry(*id).or_insert_with(|| Arc::clone(image));
            }
        }
        true
    }
}

fn length(shapes: &[u32]) -> usize {
    match *shapes {
        [CIRCLE, ..] => 5,
        [RECT | LINE, ..] => 7,
        [SPRITE, ..] => 14,
        [POLYGON, _, count, ..] => 3 + count as usize,
        [TEXT, _, _, _, _, _, bytes, ..] => 7 + bytes.div_ceil(4) as usize,
        _ => shapes.len(),
    }
}

/// Where a layer goes: finite numbers, and a scale above zero.
#[derive(Clone, Copy)]
pub struct Place {
    pub x: f64,
    pub y: f64,
    pub scale: f64,
    pub screen: Option<(f32, f32)>,
}

impl Place {
    fn size(self, word: u32) -> f32 {
        (f64::from(f32::from_bits(word)) * self.scale) as f32
    }

    fn at(self, x: u32, y: u32) -> [f32; 2] {
        let moved = |word: u32, by: f64| f64::from(f32::from_bits(word)) * self.scale + by;
        [moved(x, self.x) as f32, moved(y, self.y) as f32]
    }

    /// The start and the size of a box. The size comes from its other end, so
    /// two tiles that touch still do.
    fn sides(self, [x, y, w, h]: [u32; 4]) -> [f32; 4] {
        let side = |start: u32, size: u32, by: f64| {
            let start = f64::from(f32::from_bits(start));
            let end = start + f64::from(f32::from_bits(size));
            let start = (start * self.scale + by) as f32;
            (start, (end * self.scale + by) as f32 - start)
        };
        let ((x, w), (y, h)) = (side(x, w, self.x), side(y, h, self.y));
        [x, y, w, h]
    }

    /// Whether any of this box is on the screen. One that is no number goes
    /// on, as when it is drawn with no layer.
    fn shows(self, [left, top, right, bottom]: [f32; 4]) -> bool {
        self.screen.is_none_or(|(width, height)| {
            !(right < 0.0 || bottom < 0.0 || left > width || top > height)
        })
    }

    fn around(self, [x, y]: [f32; 2], [w, h]: [f32; 2]) -> bool {
        self.shows([x - w, y - h, x + w, y + h])
    }

    fn add(self, shape: &[u32], out: &mut Vec<u32>) {
        let words = |numbers: [f32; 4]| numbers.map(f32::to_bits);
        match *shape {
            [RECT, x, y, w, h, radius, color] => {
                let [x, y, w, h] = self.sides([x, y, w, h]);
                let (right, bottom) = (x + w, y + h);
                if self.shows([x.min(right), y.min(bottom), x.max(right), y.max(bottom)]) {
                    out.push(RECT);
                    out.extend(words([x, y, w, h]));
                    out.extend([self.size(radius).to_bits(), color]);
                }
            }
            [CIRCLE, x, y, radius, color] => {
                let (at, radius) = (self.at(x, y), self.size(radius));
                if self.around(at, [radius, radius]) {
                    out.push(CIRCLE);
                    out.extend(at.map(f32::to_bits));
                    out.extend([radius.to_bits(), color]);
                }
            }
            [LINE, x1, y1, x2, y2, width, color] => {
                let ([x1, y1], [x2, y2]) = (self.at(x1, y1), self.at(x2, y2));
                let width = self.size(width);
                let start = [x1.min(x2) - width, y1.min(y2) - width];
                let end = [x1.max(x2) + width, y1.max(y2) + width];
                if self.shows([start[0], start[1], end[0], end[1]]) {
                    out.push(LINE);
                    out.extend(words([x1, y1, x2, y2]));
                    out.extend([width.to_bits(), color]);
                }
            }
            [POLYGON, color, count, ref points @ ..] => {
                let whole = out.len();
                out.extend([POLYGON, color, count]);
                let mut bounds = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
                for point in points.chunks(2) {
                    let [x, y] = self.at(point[0], point[1]);
                    let [left, top, right, bottom] = bounds;
                    bounds = [left.min(x), top.min(y), right.max(x), bottom.max(y)];
                    out.extend([x.to_bits(), y.to_bits()]);
                }
                if !self.shows(bounds) {
                    out.truncate(whole);
                }
            }
            [TEXT, x, y, size, anchor, color, bytes, ref text @ ..] => {
                let (at, size) = (self.at(x, y), self.size(size));
                // More than any letters take, as only Java knows their width.
                let anchored = 1.0 + f32::from_bits(anchor).abs();
                let reach = size * 4.0 * bytes as f32 * anchored;
                if self.around(at, [reach, size * 2.0]) {
                    out.push(TEXT);
                    out.extend(at.map(f32::to_bits));
                    out.extend([size.to_bits(), anchor, color, bytes]);
                    out.extend_from_slice(text);
                }
            }
            [SPRITE, ref source @ .., x, y, w, h, turn, tint] => {
                let [x, y, w, h] = self.sides([x, y, w, h]);
                // Mirrored or not, it goes to the right of `x`.
                let half = [w.abs() / 2.0, h.abs() / 2.0];
                let reach = half[0] + half[1];
                if self.around([x + half[0], y + half[1]], [reach, reach]) {
                    out.push(SPRITE);
                    out.extend_from_slice(source);
                    out.extend(words([x, y, w, h]));
                    out.extend([turn, tint]);
                }
            }
            _ => {}
        }
    }
}
