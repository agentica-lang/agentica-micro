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

/// Why a text is not in the image.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Unwritten {
    /// It may have room once the image starts again.
    Full,
    /// It is larger than the image, or the pen cannot write it.
    Never,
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

/// The most texts at a time: those with no pixels never fill the image.
const MAX_WRITTEN: usize = 1 << 14;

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
    count: usize,
    pub fresh: Vec<Fresh>,
    pub pixels: Vec<u32>,
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
impl Letters {
    pub fn write(
        &mut self,
        pen: &dyn Pen,
        text: &str,
        size: f32,
        color: u32,
    ) -> Result<Written, Unwritten> {
        const WHITE: u32 = 0xFFFF_FFFF;
        let white = self.write_in(pen, text, size, WHITE)?;
        if !white.colored {
            return Ok(white);
        }
        self.write_in(pen, text, size, color | 0xFF00_0000)
    }

    fn write_in(
        &mut self,
        pen: &dyn Pen,
        text: &str,
        size: f32,
        color: u32,
    ) -> Result<Written, Unwritten> {
        let look = [size.to_bits(), color];
        if let Some(written) = self.written.get(&look).and_then(|alike| alike.get(text)) {
            return Ok(*written);
        }
        let measure = pen.measure(text, size, color).ok_or(Unwritten::Never)?;
        if self.count == MAX_WRITTEN {
            return Err(Unwritten::Full);
        }
        let (width, height) = (measure.width, measure.height);
        let mut written = Written {
            at: [0, 0],
            measure,
            colored: false,
        };
        if width > 0 && height > 0 {
            if width >= COLUMNS || height >= ROWS {
                return Err(Unwritten::Never);
            }
            written.at = place(&mut self.shelves, width, height).ok_or(Unwritten::Full)?;
            let offset = self.pixels.len();
            self.pixels.resize(offset + width * height, 0);
            let pixels = &mut self.pixels[offset..];
            if !pen.pixels(pixels) {
                self.pixels.truncate(offset);
                return Err(Unwritten::Never);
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
        let alike = self.written.entry(look).or_default();
        alike.insert(text.to_owned(), written);
        self.count += 1;
        Ok(written)
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// The frame is on its way, with the copy of the new texts or not.
    pub fn submitted(&mut self, copied: bool) {
        if copied {
            self.fresh.clear();
            self.pixels.clear();
        }
    }
}

/// Room in the lowest shelf that fits, or on a new one, with a clear pixel
/// after it.
fn place(shelves: &mut Vec<Shelf>, width: usize, height: usize) -> Option<[usize; 2]> {
    let (width, height) = (width + 1, height + 1);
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

    use super::{COLUMNS, Letters, MAX_WRITTEN, Measure, Pen, ROWS, Unwritten};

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
        assert_eq!(letters.write(&pen, "score", 20.0, RED), Ok(first));
        assert_eq!(pen.calls.get(), 1);
        assert_ne!(
            letters.write(&pen, "score", 30.0, 0).unwrap().measure,
            first.measure
        );
        assert_eq!(
            (letters.fresh.len(), letters.pixels.len()),
            (2, 1000 + 2250)
        );
        letters.submitted(true);
        assert_eq!(letters.write(&pen, "score", 20.0, 0), Ok(first));
        assert!(letters.fresh.is_empty());
        // A space has no pixels, and is no news.
        assert!(letters.write(&pen, "", 20.0, 0).is_ok());
        assert!(letters.fresh.is_empty());
        // An emoji is written white, to know it, and then in each color.
        let heart = Boxes {
            color: 0xFFFF_0000,
            ..Boxes::default()
        };
        let red = letters.write(&heart, "heart", 20.0, RED).unwrap();
        assert!(red.colored);
        assert_eq!(letters.write(&heart, "heart", 20.0, RED), Ok(red));
        assert_ne!(letters.write(&heart, "heart", 20.0, 0), Ok(red));
        assert_eq!(heart.calls.get(), 3);
    }

    /// A refused frame has a text, and the next one, with none, copies nothing.
    #[test]
    fn a_text_waits_for_its_copy() {
        let pen = Boxes::default();
        let mut letters = Letters::default();
        letters.write(&pen, "score", 20.0, 0).unwrap();
        letters.submitted(false);
        assert_eq!((letters.fresh.len(), letters.pixels.len()), (1, 1000));
        letters.write(&pen, "score", 20.0, 0).unwrap();
        letters.submitted(true);
        assert_eq!((letters.fresh.len(), letters.pixels.len()), (0, 0));
    }

    #[test]
    fn the_places_are_apart_until_the_image_is_full() {
        let pen = Boxes::default();
        let mut letters = Letters::default();
        let sizes = [16.0, 40.0, 18.0, 90.0, 25.0];
        let full = (0..100_000).find(|n| {
            let size = sizes[n % sizes.len()];
            letters.write(&pen, &format!("text {n}"), size, 0) == Err(Unwritten::Full)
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
        assert!(letters.write(&pen, "text 0", 16.0, 0).is_ok());
    }

    #[test]
    fn a_text_larger_than_the_image_never_has_room() {
        let mut letters = Letters::default();
        for (text, size) in [("x".repeat(300), 16.0), ("x".to_owned(), 1024.0)] {
            let written = letters.write(&Boxes::default(), &text, size, 0);
            assert_eq!(written, Err(Unwritten::Never));
        }
    }

    /// A blank text takes no room, and each size is another one.
    #[test]
    fn blank_texts_have_a_bound() {
        let mut letters = Letters::default();
        let mut blank = |n: usize| letters.write(&Boxes::default(), "", n as f32, 0);
        assert!((0..MAX_WRITTEN).all(|n| blank(n).is_ok()));
        assert_eq!(blank(MAX_WRITTEN), Err(Unwritten::Full));
        assert!(blank(0).is_ok());
        letters.clear();
        assert!(letters.write(&Boxes::default(), "", 0.5, 0).is_ok());
    }
}
