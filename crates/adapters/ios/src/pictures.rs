//! The PNGs of `Canvas.load`, from the folder `assets` of the app. Their sides
//! are read here, and the app decodes them with Image I/O (`app/main.m`).

use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use micro_canvas::canvas::Pictures;
use micro_canvas::image::MAX_SIDE;

// The refusals of `Pictures`.
const NO_ASSET: i32 = -1;
const NOT_PNG: i32 = -2;
const FAILED: i32 = -3;
const TOO_LARGE: i32 = -4;

const START: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0DIHDR";

/// The place of the kind of color, and a palette there.
const KIND: usize = 25;
const PALETTE: u8 = 3;

pub enum Png<'a> {
    File(&'a Path),
    Bytes(&'a [u8]),
}

/// Puts the PNG of these sides in the pixels, or answers false when nothing of it
/// decodes.
pub type Decode = fn(Png<'_>, usize, usize, &mut [u32]) -> bool;

pub struct Assets {
    pub folder: PathBuf,
    pub decode: Decode,
}

impl Assets {
    fn sides(&self, name: &str) -> Result<(usize, usize), i32> {
        use io::ErrorKind::{NotADirectory, NotFound};
        let file = File::open(self.folder.join(name)).map_err(|error| match error.kind() {
            NotFound | NotADirectory => NO_ASSET,
            _ => FAILED,
        })?;
        if file.metadata().is_ok_and(|file| file.is_dir()) {
            return Err(NO_ASSET);
        }
        let mut head = Vec::new();
        let length = START.len() + 8;
        file.take(length as u64)
            .read_to_end(&mut head)
            .map_err(|_| FAILED)?;
        let Some(&[a, b, c, d, e, f, g, h]) = head.strip_prefix(START) else {
            return Err(NOT_PNG);
        };
        let [width, height] = [[a, b, c, d], [e, f, g, h]].map(u32::from_be_bytes);
        if width == 0 || height == 0 {
            return Err(NOT_PNG);
        }
        let side = |side| usize::try_from(side).ok().filter(|side| *side <= MAX_SIDE);
        side(width).zip(side(height)).ok_or(TOO_LARGE)
    }

    fn decoded(&self, file: &Path, width: usize, height: usize, out: &mut [u32]) -> bool {
        let Some([colors, grays]) = parted(file) else {
            return (self.decode)(Png::File(file), width, height, out);
        };
        let mut alphas = vec![0; out.len()];
        let decoded = (self.decode)(Png::Bytes(&colors), width, height, out)
            && (self.decode)(Png::Bytes(&grays), width, height, &mut alphas);
        for (pixel, gray) in out.iter_mut().zip(alphas) {
            *pixel = *pixel & 0xFF_FFFF | gray << 24;
        }
        decoded
    }
}

/// The PNG of a palette with alphas as two that have none: its colors, and its
/// alphas as grays. Image I/O puts an alpha twice in the colors of a palette of
/// less than 8 bits. `None` for any other file.
fn parted(file: &Path) -> Option<[Vec<u8>; 2]> {
    let mut file = File::open(file).ok()?;
    let mut png = vec![0; KIND + 1];
    file.read_exact(&mut png).ok()?;
    if png[KIND] != PALETTE {
        return None;
    }
    file.read_to_end(&mut png).ok()?;
    parts(&png)
}

fn parts(png: &[u8]) -> Option<[Vec<u8>; 2]> {
    let (signature, mut rest) = png.split_at_checked(8)?;
    let [mut colors, mut grays] = [signature.to_vec(), signature.to_vec()];
    // How many colors, and where their grays go.
    let mut palette = None;
    let mut alphas = None;
    while let Some((chunk, next)) = first(rest) {
        let body = &chunk[8..chunk.len() - 4];
        match &chunk[4..8] {
            b"PLTE" if palette.is_none() => {
                palette = Some((body.len() / 3, grays.len()));
                colors.extend(chunk);
            }
            b"tRNS" => alphas = alphas.or(palette.map(|_| body)),
            b"gAMA" | b"cHRM" | b"iCCP" | b"sRGB" | b"cICP" => colors.extend(chunk),
            // None before the pixels: one that comes after them does not count.
            b"IDAT" if alphas.is_none() => return None,
            _ => {
                colors.extend(chunk);
                grays.extend(chunk);
            }
        }
        rest = next;
    }
    // A file that is cut ends in the middle of a chunk.
    colors.extend(rest);
    grays.extend(rest);
    let ((count, place), alphas) = palette.zip(alphas)?;
    // As on Android, more alphas than colors are none.
    let alphas = if alphas.len() > count { &[] } else { alphas };
    let whole = alphas.iter().chain(std::iter::repeat(&255)).take(count);
    let mut chunk = ((count * 3) as u32).to_be_bytes().to_vec();
    chunk.extend(b"PLTE");
    chunk.extend(whole.flat_map(|alpha| [*alpha; 3]));
    chunk.extend(crc(&chunk[4..]).to_be_bytes());
    grays.splice(place..place, chunk);
    Some([colors, grays])
}

/// The first chunk: the length of its body, its kind, the body and the CRC. Then
/// the bytes after it.
fn first(png: &[u8]) -> Option<(&[u8], &[u8])> {
    let length = u32::from_be_bytes(*png.first_chunk()?);
    png.split_at_checked(usize::try_from(length).ok()?.checked_add(12)?)
}

/// The CRC-32 that ends a chunk.
fn crc(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0, |crc, byte| {
        (0..8).fold(crc ^ u32::from(*byte), |crc, _| {
            (crc >> 1) ^ ((crc & 1) * 0xEDB8_8320)
        })
    })
}

impl Pictures for Assets {
    fn bounds(&self, name: &str) -> i32 {
        self.sides(name)
            .map_or_else(|refusal| refusal, |(w, h)| (w << 12 | h) as i32)
    }

    fn pixels(&self, name: &str, out: &mut [u32]) -> i32 {
        match self.sides(name) {
            Ok((width, height)) if width * height == out.len() => {
                let decoded = self.decoded(&self.folder.join(name), width, height, out);
                if decoded { out.len() as i32 } else { NOT_PNG }
            }
            Ok(_) => FAILED,
            Err(refusal) => refusal,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COLORS: [[u8; 3]; 3] = [[10, 20, 30], [40, 50, 60], [70, 80, 90]];

    fn put(png: &mut Vec<u8>, kind: &[u8], body: &[u8]) {
        png.extend((body.len() as u32).to_be_bytes());
        let start = png.len();
        png.extend([kind, body].concat());
        png.extend(crc(&png[start..]).to_be_bytes());
    }

    /// Eight pixels a row, and no compression.
    fn png(bits: u8, alphas: &[u8], rows: &[[u8; 8]]) -> Vec<u8> {
        let mut png = START[..8].to_vec();
        let sides = [0, 0, 0, 8, 0, 0, 0, rows.len() as u8];
        put(
            &mut png,
            b"IHDR",
            &[&sides[..], &[bits, PALETTE, 0, 0, 0]].concat(),
        );
        put(&mut png, b"gAMA", &[0, 0, 0xB1, 0x8F]);
        put(&mut png, b"PLTE", COLORS.as_flattened());
        put(&mut png, b"tRNS", alphas);
        let pack = |row: &[u8; 8]| {
            let all = row
                .iter()
                .fold(0u64, |all, index| all << bits | u64::from(*index));
            [&[0], &all.to_be_bytes()[8 - usize::from(bits)..]].concat()
        };
        // The 2 bytes of zlib and the 5 of a block are not looked at.
        let pixels = [vec![0; 7], rows.iter().flat_map(pack).collect()].concat();
        put(&mut png, b"IDAT", &pixels);
        put(&mut png, b"IEND", &[]);
        png
    }

    /// A PNG of `png` above with no alphas. A pixel that is not there has the
    /// first color and one past the palette the last, as with Image I/O.
    fn decode(png: &[u8]) -> Vec<[u8; 3]> {
        let bits = usize::from(png[24]);
        let at = |kind: &[u8]| png.windows(4).position(|four| four == kind).unwrap();
        assert!(!png.windows(4).any(|four| four == b"tRNS"));
        let palette = &png[at(b"PLTE") + 4..at(b"PLTE") + 4 + 9];
        let pixels = &png[at(b"IDAT") + 4 + 7..];
        let index = |place: usize| {
            let (row, bit) = (place / 8, place % 8 * bits);
            let byte = pixels.get(row * (bits + 1) + 1 + bit / 8).unwrap_or(&0);
            usize::from(*byte) >> (8 - bits - bit % 8) & ((1 << bits) - 1)
        };
        (0..8 * usize::from(png[23]))
            .map(|place| palette.as_chunks().0[index(place).min(2)])
            .collect()
    }

    #[test]
    fn a_palette_and_its_alphas_are_two_pictures() {
        let wide = [[0, 1, 2, 0, 2, 1, 0, 2], [3, 0, 1, 2, 2, 1, 0, 3]];
        let narrow = [[0, 1, 1, 0, 0, 1, 0, 1], [1, 1, 0, 0, 1, 0, 1, 0]];
        // The alphas in the file, and those of the three colors.
        let alphas: [(&[u8], [u8; 3]); 4] = [
            (&[0, 128], [0, 128, 255]),
            (&[32, 200, 7], [32, 200, 7]),
            (&[1, 2, 3, 4], [255; 3]),
            (&[], [255; 3]),
        ];
        for (bits, rows) in [(1, narrow), (2, wide), (4, wide), (8, wide)] {
            for (given, each) in alphas {
                let file = png(bits, given, &rows);
                let [colors, grays] = parts(&file).unwrap();
                let indexes = rows
                    .as_flattened()
                    .iter()
                    .map(|index| usize::from(*index).min(2));
                let (is, should): (Vec<_>, Vec<_>) = indexes
                    .map(|index| (COLORS[index], [each[index]; 3]))
                    .unzip();
                assert_eq!(
                    (decode(&colors), decode(&grays)),
                    (is, should),
                    "{bits} {given:?}"
                );
                assert!(!grays.windows(4).any(|four| four == b"gAMA"));
                for mut rest in [&colors[8..], &grays[8..]] {
                    while let Some((chunk, next)) = first(rest) {
                        let (body, end) = chunk.split_last_chunk().unwrap();
                        assert_eq!(crc(&body[4..]), u32::from_be_bytes(*end));
                        rest = next;
                    }
                    assert!(rest.is_empty());
                }
            }
        }
    }

    /// The four pixels of `palette.png`, one of each color.
    fn four(png: Png<'_>, _: usize, _: usize, out: &mut [u32]) -> bool {
        let Png::Bytes(png) = png else { return false };
        let at = png.windows(4).position(|four| four == b"PLTE").unwrap() + 4;
        for (pixel, [red, green, blue]) in out.iter_mut().zip(png[at..].as_chunks().0) {
            *pixel = u32::from_be_bytes([255, *red, *green, *blue]);
        }
        true
    }

    #[test]
    fn a_pixel_has_its_color_and_its_alpha() {
        let load = |decode| {
            let folder = "../../../fixtures/ios/assets".into();
            let mut out = [0; 4];
            let answer = Assets { folder, decode }.pixels("palette.png", &mut out);
            (answer, out)
        };
        let words = [0xFFE0_4020, 0x8040_C080, 0x20C8_6432, 0xFF10_2030];
        assert_eq!(load(four), (4, words));
        // The alphas do not decode: the first of them is 255.
        let no_alphas: Decode =
            |png, width, height, out| four(png, width, height, out) && out[0] != u32::MAX;
        assert_eq!(load(no_alphas).0, NOT_PNG);
    }

    /// The second row is not there. At any other length there is no panic.
    #[test]
    fn a_palette_that_is_cut_has_its_first_rows() {
        let rows = [[2, 1, 2, 1, 2, 1, 2, 1]; 2];
        let file = png(8, &[9, 128], &rows);
        let [colors, grays] = parts(&file[..file.len() - 12 - 4 - 9]).unwrap();
        let (is, should) = (decode(&colors), decode(&grays));
        assert_eq!((is[0], is[1], is[8]), (COLORS[2], COLORS[1], COLORS[0]));
        assert_eq!(
            (should[0], should[1], should[8]),
            ([255; 3], [128; 3], [9; 3])
        );
        for length in 0..file.len() {
            parts(&file[..length]);
        }
        for place in 8..file.len() {
            let mut broken = file.clone();
            broken[place] = 255;
            parts(&broken);
        }
    }

    #[test]
    fn a_chunk_ends_with_its_crc() {
        assert_eq!(crc(b"IEND"), 0xAE42_6082);
    }
}
