//! The images of `Canvas`: made once by the program, held by it and by the
//! frames that show them, and gone with the last of these.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use crate::gpu::TextureKey;

/// The most bytes of all the images of a run: the biggest one is 16 MiB and
/// its fixed part.
const MAX_BYTES: usize = 17 * 1024 * 1024;

/// What a small image takes besides its pixels, so a million of them are
/// refused too.
const FIXED: usize = 256;

/// Any phone draws an image of this many pixels a side.
pub const MAX_SIDE: usize = 2048;

pub const SIZE: &str = "an image needs whole rows, of 1 to 2048 pixels a side";
const NO_COLOR: &str = "a pixel is past the end of the palette";
pub const TOO_MANY: &str = "the images take more than 17 MiB";

/// The next image token. Starts past those of the textures that are
/// no image of a program (`TextureKey`) and only ever climbs, so a token is never
/// reused by a later image — unlike a pointer, which a freed
/// image's successor can reuse at the same address.
static NEXT_TOKEN: AtomicU64 = AtomicU64::new(TextureKey::LETTERS.token + 1);

fn next_token() -> u64 {
    NEXT_TOKEN.fetch_add(1, Ordering::Relaxed)
}

/// Colors are 0xAARRGGBB.
#[derive(Debug)]
pub struct Image {
    pub columns: usize,
    pub pixels: Vec<u32>,
    used: Arc<AtomicUsize>,
    token: u64,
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
            token: next_token(),
        })
    }

    /// An image of decoded `0xAARRGGBB` pixels, as `Canvas.load` makes
    /// from a PNG: the same sides and the same charge as `new`, with no
    /// palette between. The alpha of each pixel is kept as decoded.
    pub fn from_argb(
        columns: i64,
        rows: i64,
        pixels: Vec<u32>,
        used: &Arc<AtomicUsize>,
    ) -> Result<Self, &'static str> {
        let columns = usize::try_from(columns).map_err(|_| SIZE)?;
        let rows = usize::try_from(rows).map_err(|_| SIZE)?;
        let sides = 1..=MAX_SIDE;
        let whole = pixels.len() == columns.saturating_mul(rows);
        if !whole || !sides.contains(&columns) || !sides.contains(&rows) {
            return Err(SIZE);
        }
        let bytes = Self::bytes(pixels.len());
        if used.load(Ordering::Relaxed) + bytes > MAX_BYTES {
            return Err(TOO_MANY);
        }
        used.fetch_add(bytes, Ordering::Relaxed);
        Ok(Self {
            columns,
            pixels,
            used: Arc::clone(used),
            token: next_token(),
        })
    }

    /// This image's unique token, minted when it was built. The
    /// Vulkan texture cache keys on it: two images built at
    /// different times never share one, whatever their ids,
    /// sides or addresses.
    pub fn token(&self) -> u64 {
        self.token
    }

    /// Whether an image of `columns` by `rows` pixels fits the charge
    /// `used` holds, before the pixels are decoded or held.
    pub fn fits(columns: usize, rows: usize, used: &AtomicUsize) -> bool {
        let sides = 1..=MAX_SIDE;
        let count = columns.saturating_mul(rows);
        sides.contains(&columns)
            && sides.contains(&rows)
            && used.load(Ordering::Relaxed) + Self::bytes(count) <= MAX_BYTES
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

#[cfg(test)]
mod tests {
    use super::*;

    fn used() -> Arc<AtomicUsize> {
        Arc::new(AtomicUsize::new(0))
    }

    #[test]
    fn decoded_pixels_keep_their_alpha_and_charge() {
        let used = used();
        let pixels = [0x0000_0000, 0x80FF_0000, 0xFFFF_FFFF, 0x0102_0304];
        let image = Image::from_argb(2, 2, pixels.to_vec(), &used).unwrap();
        assert_eq!(image.pixels, pixels);
        assert_eq!(image.rows(), 2);
        let charge = used.load(Ordering::Relaxed);
        assert_eq!(charge, FIXED + 4 * 4);
        drop(image);
        assert_eq!(used.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn decoded_images_obey_the_same_sides_and_cap() {
        let used = used();
        for (columns, rows) in [(0, 1), (1, 0), (2049, 1), (1, 2049), (-1, 1)] {
            assert_eq!(
                Image::from_argb(columns, rows, vec![0], &used).err(),
                Some(SIZE),
                "{columns}x{rows}"
            );
        }
        assert_eq!(
            Image::from_argb(2, 2, vec![0, 0, 0], &used).err(),
            Some(SIZE)
        );
        assert!(!Image::fits(2049, 1, &used));
        assert!(Image::fits(2048, 2048, &used));
        // One biggest image fits; a second one does not.
        let big = vec![0xFFFF_FFFF; 2048 * 2048];
        let image = Image::from_argb(2048, 2048, big.clone(), &used).unwrap();
        assert!(Image::fits(1, 1, &used));
        assert!(!Image::fits(2048, 2048, &used));
        assert_eq!(
            Image::from_argb(2048, 2048, big, &used).err(),
            Some(TOO_MANY)
        );
        drop(image);
        assert_eq!(used.load(Ordering::Relaxed), 0);
    }
}
