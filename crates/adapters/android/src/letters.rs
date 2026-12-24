//! The texts that Vulkan draws. Java writes each new one once, white, in a
//! place of one image (`Letters.java`), and a frame draws those places as it
//! does sprites, with the color of the text as the tint. One with an emoji is
//! written once more for each color. When the image is full it starts again
//! with the texts of the frame.

use std::collections::HashMap;

/// The sides of the image.
pub(crate) const COLUMNS: usize = 2048;
pub(crate) const ROWS: usize = 1024;

/// The pixels of a text around its start on the baseline, and how far it goes.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Measure {
    pub left: i32,
    pub top: i32,
    pub width: usize,
    pub height: usize,
    pub advance: f32,
}

/// Who writes a text of a size in pixels and an opaque color.
pub(crate) trait Pen {
    fn measure(&self, text: &str, size: f32, color: u32) -> Option<Measure>;

    /// The one measured last, as `0xAARRGGBB` in rows of its width.
    fn pixels(&self, out: &mut [u32]) -> bool;
}

/// A text in the image.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Written {
    pub at: [usize; 2],
    pub measure: Measure,
    /// It has its colors, so the tint has only the alpha.
    pub colored: bool,
}

/// A place whose pixels, from `offset` on, are not in the image yet.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) struct Fresh {
    pub at: [usize; 2],
    pub size: [usize; 2],
    pub offset: usize,
}

struct Shelf {
    top: usize,
    height: usize,
    used: usize,
}

#[derive(Default)]
pub(crate) struct Letters {
    shelves: Vec<Shelf>,
    /// By the bits of the size and the color, and then by the text.
    written: HashMap<[u32; 2], HashMap<String, Written>>,
    pub fresh: Vec<Fresh>,
    pub pixels: Vec<u32>,
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
impl Letters {
    /// `None` when there is no room left, or the pen cannot.
    pub fn write(&mut self, pen: &dyn Pen, text: &str, size: f32, color: u32) -> Option<Written> {
        const WHITE: u32 = 0xFFFF_FFFF;
        let white = self.write_in(pen, text, size, WHITE)?;
        if !white.colored {
            return Some(white);
        }
        self.write_in(pen, text, size, color | 0xFF00_0000)
    }

    fn write_in(&mut self, pen: &dyn Pen, text: &str, size: f32, color: u32) -> Option<Written> {
        let alike = self.written.entry([size.to_bits(), color]).or_default();
        if let Some(written) = alike.get(text) {
            return Some(*written);
        }
        let measure = pen.measure(text, size, color)?;
        let (width, height) = (measure.width, measure.height);
        let mut written = Written {
            at: [0, 0],
            measure,
            colored: false,
        };
        if width > 0 && height > 0 {
            written.at = place(&mut self.shelves, width, height)?;
            let offset = self.pixels.len();
            self.pixels.resize(offset + width * height, 0);
            let pixels = &mut self.pixels[offset..];
            if !pen.pixels(pixels) {
                self.pixels.truncate(offset);
                return None;
            }
            written.colored = pixels
                .iter()
                .any(|pixel| pixel >> 24 != 0 && pixel << 8 != 0xFFFF_FF00);
            self.fresh.push(Fresh {
                at: written.at,
                size: [width, height],
                offset,
            });
        }
        alike.insert(text.to_owned(), written);
        Some(written)
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// The image has all the pixels.
    pub fn uploaded(&mut self) {
        self.fresh.clear();
        self.pixels.clear();
    }
}

/// Room in the lowest shelf that fits, or on a new one, with a clear pixel
/// after it.
fn place(shelves: &mut Vec<Shelf>, width: usize, height: usize) -> Option<[usize; 2]> {
    let (width, height) = (width + 1, height + 1);
    if width > COLUMNS {
        return None;
    }
    let fits = |shelf: &&mut Shelf| shelf.height >= height && shelf.used + width <= COLUMNS;
    let best = shelves
        .iter_mut()
        .filter(fits)
        .min_by_key(|shelf| shelf.height);
    let top = best.as_ref().map(|shelf| shelf.height);
    if let Some(shelf) = best
        && top <= Some(height * 3 / 2)
    {
        let at = [shelf.used, shelf.top];
        shelf.used += width;
        return Some(at);
    }
    let top = shelves.last().map_or(0, |shelf| shelf.top + shelf.height);
    if top + height > ROWS {
        return None;
    }
    shelves.push(Shelf {
        top,
        height,
        used: width,
    });
    Some([0, top])
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::{COLUMNS, Letters, Measure, Pen, ROWS};

    const RED: u32 = 0x80FF_0000;

    /// Writes each letter as a box of the size, half as wide.
    #[derive(Default)]
    struct Boxes {
        calls: Cell<usize>,
        color: u32,
    }

    impl Pen for Boxes {
        fn measure(&self, text: &str, size: f32, _: u32) -> Option<Measure> {
            self.calls.set(self.calls.get() + 1);
            Some(Measure {
                width: text.len() * size as usize / 2,
                height: size as usize,
                ..Measure::default()
            })
        }

        fn pixels(&self, out: &mut [u32]) -> bool {
            out.fill(self.color);
            true
        }
    }

    #[test]
    fn a_text_is_written_once_for_each_size() {
        let pen = Boxes {
            color: 0x80FF_FFFF,
            ..Boxes::default()
        };
        let mut letters = Letters::default();
        let first = letters.write(&pen, "score", 20.0, 0).unwrap();
        assert!(!first.colored);
        assert_eq!(letters.write(&pen, "score", 20.0, RED), Some(first));
        assert_eq!(pen.calls.get(), 1);
        assert_ne!(
            letters.write(&pen, "score", 30.0, 0).unwrap().measure,
            first.measure
        );
        assert_eq!(
            (letters.fresh.len(), letters.pixels.len()),
            (2, 1000 + 2250)
        );
        letters.uploaded();
        assert_eq!(letters.write(&pen, "score", 20.0, 0), Some(first));
        assert!(letters.fresh.is_empty());
        // A space has no pixels, and is no news.
        assert!(letters.write(&pen, "", 20.0, 0).is_some());
        assert!(letters.fresh.is_empty());
        // An emoji is written white, to know it, and then in each color.
        let heart = Boxes {
            color: 0xFFFF_0000,
            ..Boxes::default()
        };
        let red = letters.write(&heart, "heart", 20.0, RED).unwrap();
        assert!(red.colored);
        assert_eq!(letters.write(&heart, "heart", 20.0, RED), Some(red));
        assert_ne!(letters.write(&heart, "heart", 20.0, 0), Some(red));
        assert_eq!(heart.calls.get(), 3);
    }

    #[test]
    fn the_places_are_apart_until_the_image_is_full() {
        let pen = Boxes::default();
        let mut letters = Letters::default();
        let sizes = [16.0, 40.0, 18.0, 90.0, 25.0];
        let full = (0..100_000).find(|n| {
            let size = sizes[n % sizes.len()];
            letters.write(&pen, &format!("text {n}"), size, 0).is_none()
        });
        assert!(full > Some(200), "{full:?}");
        let mut taken = vec![false; COLUMNS * ROWS];
        for fresh in &letters.fresh {
            let ([x, y], [width, height]) = (fresh.at, fresh.size);
            for row in y..y + height {
                for pixel in &mut taken[row * COLUMNS + x..][..width] {
                    assert!(!std::mem::replace(pixel, true), "{:?}", fresh.at);
                }
            }
        }
        letters.clear();
        assert!(letters.write(&pen, "text 0", 16.0, 0).is_some());
        assert!(letters.write(&pen, &"x".repeat(300), 16.0, 0).is_none());
    }
}
