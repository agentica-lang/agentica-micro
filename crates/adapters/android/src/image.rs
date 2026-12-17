//! The images of `Canvas`: made once by the program, held by it and by the
//! frames that show them, and gone with the last of these.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The most bytes of all the images of a run: the biggest one is 16 MiB and
/// its fixed part.
const MAX_BYTES: usize = 17 * 1024 * 1024;

/// What a small image takes besides its pixels, so a million of them are
/// refused too.
const FIXED: usize = 256;

/// Any phone draws an image of this many pixels a side.
const MAX_SIDE: usize = 2048;

const SIZE: &str = "an image needs whole rows, of 1 to 2048 pixels a side";
const NO_COLOR: &str = "a pixel is past the end of the palette";
const TOO_MANY: &str = "the images take more than 17 MiB";

/// Colors are 0xAARRGGBB.
#[derive(Debug)]
pub struct Image {
    pub columns: usize,
    pub pixels: Vec<u32>,
    used: Arc<AtomicUsize>,
}

impl Image {
    /// Each pixel is a place in the palette. `used` counts the bytes of the
    /// images that live.
    pub fn new(
        columns: i64,
        pixels: &[u8],
        palette: &[u32],
        used: &Arc<AtomicUsize>,
    ) -> Result<Self, &'static str> {
        let sides = 1..=MAX_SIDE;
        let columns = usize::try_from(columns).map_err(|_| SIZE)?;
        let whole = sides.contains(&columns) && pixels.len().is_multiple_of(columns);
        if !whole || !sides.contains(&(pixels.len() / columns)) {
            return Err(SIZE);
        }
        let bytes = Self::bytes(pixels.len());
        if used.load(Ordering::Relaxed) + bytes > MAX_BYTES {
            return Err(TOO_MANY);
        }
        let colors = pixels
            .iter()
            .map(|place| palette.get(usize::from(*place)).copied());
        let pixels = colors.collect::<Option<_>>().ok_or(NO_COLOR)?;
        used.fetch_add(bytes, Ordering::Relaxed);
        Ok(Self {
            columns,
            pixels,
            used: Arc::clone(used),
        })
    }

    fn bytes(pixels: usize) -> usize {
        FIXED + pixels * 4
    }

    pub fn rows(&self) -> usize {
        self.pixels.len() / self.columns
    }
}

impl PartialEq for Image {
    fn eq(&self, other: &Self) -> bool {
        (self.columns, &self.pixels) == (other.columns, &other.pixels)
    }
}

impl Drop for Image {
    fn drop(&mut self) {
        self.used
            .fetch_sub(Self::bytes(self.pixels.len()), Ordering::Relaxed);
    }
}
