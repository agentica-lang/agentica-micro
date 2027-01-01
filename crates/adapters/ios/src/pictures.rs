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

/// Puts the PNG of these sides in the pixels, or answers false when nothing of it
/// decodes.
pub type Decode = fn(&Path, usize, usize, &mut [u32]) -> bool;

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
}

impl Pictures for Assets {
    fn bounds(&self, name: &str) -> i32 {
        self.sides(name)
            .map_or_else(|refusal| refusal, |(w, h)| (w << 12 | h) as i32)
    }

    fn pixels(&self, name: &str, out: &mut [u32]) -> i32 {
        match self.sides(name) {
            Ok((width, height)) if width * height == out.len() => {
                let decoded = (self.decode)(&self.folder.join(name), width, height, out);
                if decoded { out.len() as i32 } else { NOT_PNG }
            }
            Ok(_) => FAILED,
            Err(refusal) => refusal,
        }
    }
}
