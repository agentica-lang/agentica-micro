//! A small GIF89a decoder for the badge panel: global or local
//! palettes, transparency, extension skipping, the four disposal
//! methods, and LZW decompression into an indexed composite
//! canvas the caller scales and presents. Interlaced frames are
//! accepted. Malformed input ends the stream (`None`) instead of
//! panicking, like the rest of the board code.

use alloc::vec::Vec;

fn buffer<T: Copy>(len: usize, value: T) -> Option<Vec<T>> {
    let mut pixels = Vec::new();
    pixels.try_reserve_exact(len).ok()?;
    pixels.resize(len, value);
    Some(pixels)
}

/// The longest LZW code the format allows.
const MAX_CODE: usize = 4096;

/// One animation in RAM or flash, decoded frame by frame.
pub struct Gif<'a> {
    data: &'a [u8],
    /// Scan position outside frame data.
    pos: usize,
    /// First position after the header and global palette: where
    /// a loop restarts.
    start: usize,
    width: u16,
    height: u16,
    palette: [[u8; 3]; 256],
    global: [[u8; 3]; 256],
    /// The composited frame in packed RGB565, one per pixel:
    /// indices would be wrong wherever a frame brings its own
    /// palette, since leftovers from earlier frames must keep
    /// the colors they were drawn with.
    canvas: Vec<u16>,
    /// The background color in packed RGB565, for disposal 2.
    background565: u16,
    /// Disposal pending from the frame just shown: mode, then the
    /// frame rectangle it applies to.
    disposal: (u8, u16, u16, u16, u16),
    /// Snapshot of the frame rectangle, for disposal 3.
    saved: Vec<u16>,
    // LZW scratch, reused across frames.
    prefix: Vec<u16>,
    suffix: Vec<u8>,
    stack: Vec<u8>,
}

/// Packs an RGB888 triple into RGB565 bits.
fn pack565([r, g, b]: [u8; 3]) -> u16 {
    (((r >> 3) as u16) << 11) | (((g >> 2) as u16) << 5) | (b >> 3) as u16
}

/// Reads a little-endian `u16` at `at`.
fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    let lo = *data.get(at)? as u16;
    let hi = *data.get(at + 1)? as u16;
    Some(lo | hi << 8)
}

/// Copies `entries` RGB888 palette entries from `at` into
/// `palette`; returns the bytes consumed.
fn read_palette(
    data: &[u8],
    at: usize,
    entries: usize,
    palette: &mut [[u8; 3]; 256],
) -> Option<usize> {
    let rgb = data.get(at..at + entries * 3)?;
    for (i, slot) in palette.iter_mut().take(entries).enumerate() {
        let (r, g, b) = (*rgb.get(i * 3)?, *rgb.get(i * 3 + 1)?, *rgb.get(i * 3 + 2)?);
        *slot = [r, g, b];
    }
    Some(entries * 3)
}

/// The next sub-block byte of a compressed stream: sub-block
/// length bytes are skipped in flight.
struct Bits<'a> {
    data: &'a [u8],
    at: usize,
    left: usize,
    buffer: u32,
    bits: u32,
}

impl Bits<'_> {
    fn byte(&mut self) -> Option<u8> {
        if self.left == 0 {
            let size = *self.data.get(self.at)? as usize;
            self.at += 1;
            if size == 0 {
                return None;
            }
            self.left = size;
        }
        let byte = *self.data.get(self.at)?;
        self.at += 1;
        self.left -= 1;
        Some(byte)
    }

    fn code(&mut self, width: u32) -> Option<u16> {
        while self.bits < width {
            let byte = self.byte()? as u32;
            self.buffer |= byte << self.bits;
            self.bits += 8;
        }
        let code = (self.buffer & ((1u32 << width) - 1)) as u16;
        self.buffer >>= width;
        self.bits -= width;
        Some(code)
    }
}

impl<'a> Gif<'a> {
    /// Parses the header and global palette. `None` when the data
    /// is not a GIF or is truncated before the first frame.
    pub fn new(data: &'a [u8]) -> Option<Self> {
        if data.get(..6)? != b"GIF87a" && data.get(..6)? != b"GIF89a" {
            return None;
        }
        let width = u16_at(data, 6)?;
        let height = u16_at(data, 8)?;
        let packed = *data.get(10)?;
        let background = *data.get(11)?;
        let mut palette = [[0u8; 3]; 256];
        let mut pos = 13;
        if packed & 0x80 != 0 {
            let entries = 2usize << (packed & 0x07);
            pos += read_palette(data, pos, entries, &mut palette)?;
        }
        if width == 0 || height == 0 {
            return None;
        }
        let background565 = pack565(palette[background as usize]);
        let canvas = buffer(width as usize * height as usize, background565)?;
        Some(Self {
            data,
            pos,
            start: pos,
            width,
            height,
            palette,
            global: palette,
            background565,
            canvas,
            disposal: (0, 0, 0, 0, 0),
            saved: Vec::new(),
            prefix: buffer(MAX_CODE, 0)?,
            suffix: buffer(MAX_CODE, 0)?,
            stack: buffer(MAX_CODE, 0)?,
        })
    }

    /// The logical screen size.
    pub fn size(&self) -> (u16, u16) {
        (self.width, self.height)
    }

    /// The composited frame last decoded, packed RGB565.
    pub fn pixels(&self) -> &[u16] {
        &self.canvas
    }

    /// Applies the disposal the previous frame asked for.
    fn apply_disposal(&mut self) {
        let (mode, x, y, w, h) = self.disposal;
        self.disposal = (0, 0, 0, 0, 0);
        let (x, y, w, h) = (x as usize, y as usize, w as usize, h as usize);
        match mode {
            // Restore to the background color.
            2 => {
                for row in y..y + h {
                    let at = row * self.width as usize + x;
                    if let Some(line) = self.canvas.get_mut(at..at + w) {
                        line.fill(self.background565);
                    }
                }
            }
            // Restore the snapshot taken before the frame.
            3 => {
                for (i, row) in (y..y + h).enumerate() {
                    let at = row * self.width as usize + x;
                    if let (Some(line), Some(saved)) = (
                        self.canvas.get_mut(at..at + w),
                        self.saved.get(i * w..(i + 1) * w),
                    ) {
                        line.copy_from_slice(saved);
                    }
                }
            }
            _ => {}
        }
    }

    /// Skips the sub-blocks at the scan position.
    fn skip_blocks(&mut self) -> Option<()> {
        loop {
            let size = *self.data.get(self.pos)? as usize;
            self.pos += 1;
            if size == 0 {
                return Some(());
            }
            self.pos += size;
        }
    }

    /// Decodes the next frame into the composite canvas and
    /// returns its delay in centiseconds. Loops back to the first
    /// frame at the end of the data; `None` means malformed input.
    pub fn next_frame(&mut self) -> Option<u16> {
        self.apply_disposal();
        let mut delay = 10u16;
        let mut transparent: Option<u8> = None;
        let mut disposal = 0u8;
        // A file with no frame at all (header, then trailer) must
        // end the stream, not loop back to the trailer forever.
        let mut looped = false;
        loop {
            match *self.data.get(self.pos)? {
                // Trailer: loop the animation.
                0x3B => {
                    if looped {
                        return None;
                    }
                    looped = true;
                    self.pos = self.start;
                    self.canvas.fill(self.background565);
                    self.disposal = (0, 0, 0, 0, 0);
                }
                // Extension: graphic control is read, the rest skipped.
                0x21 => {
                    let label = *self.data.get(self.pos + 1)?;
                    self.pos += 2;
                    if label == 0xF9 {
                        let size = *self.data.get(self.pos)? as usize + 1;
                        let block = self.data.get(self.pos + 1..self.pos + size)?;
                        if let (Some(&packed), Some(&index)) = (block.first(), block.get(3)) {
                            if packed & 0x01 != 0 {
                                transparent = Some(index);
                            }
                            disposal = (packed >> 2) & 0x07;
                        }
                        delay = u16_at(block, 1)?;
                        self.pos += size;
                        // Block terminator.
                        self.pos += 1;
                    } else {
                        self.skip_blocks()?;
                    }
                }
                // Image descriptor.
                0x2C => {
                    self.pos += 1;
                    let x = u16_at(self.data, self.pos)?;
                    let y = u16_at(self.data, self.pos + 2)?;
                    let w = u16_at(self.data, self.pos + 4)?;
                    let h = u16_at(self.data, self.pos + 6)?;
                    let packed = *self.data.get(self.pos + 8)?;
                    self.pos += 9;
                    self.palette = self.global;
                    if packed & 0x80 != 0 {
                        let entries = 2usize << (packed & 0x07);
                        self.pos += read_palette(self.data, self.pos, entries, &mut self.palette)?;
                    }
                    if w == 0 || h == 0 {
                        return None;
                    }
                    if disposal == 3 {
                        self.saved.clear();
                        self.saved.try_reserve_exact(w as usize * h as usize).ok()?;
                        for row in y as usize..(y + h) as usize {
                            let at = row * self.width as usize + x as usize;
                            let line = self.canvas.get(at..at + w as usize)?;
                            self.saved.extend_from_slice(line);
                        }
                    }
                    self.disposal = (disposal, x, y, w, h);
                    let minimum = *self.data.get(self.pos)?;
                    self.pos += 1;
                    let mut bits = Bits {
                        data: self.data,
                        at: self.pos,
                        left: 0,
                        buffer: 0,
                        bits: 0,
                    };
                    self.decode(
                        &mut bits,
                        minimum,
                        x,
                        y,
                        w,
                        h,
                        packed & 0x40 != 0,
                        transparent,
                    )?;
                    // The bit reader stops at a sub-block boundary;
                    // step over whatever it did not consume.
                    self.pos = bits.at + bits.left;
                    self.skip_blocks()?;
                    return Some(delay);
                }
                _ => return None,
            }
        }
    }

    /// One LZW stream into the frame rectangle. `interlaced`
    /// remaps the output rows to the GIF pass order.
    #[allow(clippy::too_many_arguments)]
    fn decode(
        &mut self,
        bits: &mut Bits<'_>,
        minimum: u8,
        x: u16,
        y: u16,
        w: u16,
        h: u16,
        interlaced: bool,
        transparent: Option<u8>,
    ) -> Option<()> {
        if !(2..=8).contains(&minimum) {
            return None;
        }
        let clear = 1u16 << minimum;
        let eoi = clear + 1;
        let (width, total) = (self.width as usize, w as usize * h as usize);
        let mut emitted = 0usize;
        let mut previous: Option<u16> = None;
        // (code size, next free entry) and the reset that restores them.
        let (mut code_size, mut next) = (minimum as u32 + 1, eoi + 1);
        let reset = |prefix: &mut [u16], suffix: &mut [u8]| {
            for (i, (pre, suf)) in prefix.iter_mut().zip(suffix.iter_mut()).enumerate() {
                *pre = u16::MAX;
                *suf = i.min(255) as u8;
            }
        };
        reset(&mut self.prefix, &mut self.suffix);
        // Row of the next output pixel, in pass order when interlaced.
        let row_of = |mut row: usize| {
            if !interlaced {
                return row;
            }
            for (first, step) in [(0, 8), (4, 8), (2, 4), (1, 2)] {
                let count = (h as usize).saturating_sub(first).div_ceil(step);
                if row < count {
                    return first + row * step;
                }
                row -= count;
            }
            row
        };
        // A stream that runs out before the frame is complete
        // (no end code and not enough pixels) is malformed, not
        // a short frame.
        let mut done = false;
        while let Some(code) = bits.code(code_size) {
            if code == clear {
                reset(&mut self.prefix, &mut self.suffix);
                code_size = minimum as u32 + 1;
                next = eoi + 1;
                previous = None;
                continue;
            }
            if code == eoi {
                done = true;
                break;
            }
            // The entry this code names; the KwKwK case (code is
            // the entry about to be added) is spelled out below.
            let first = if code < next {
                let mut at = code;
                while *self.prefix.get(at as usize)? != u16::MAX {
                    at = *self.prefix.get(at as usize)?;
                }
                *self.suffix.get(at as usize)?
            } else if code == next {
                let prev = previous?;
                let mut at = prev;
                while *self.prefix.get(at as usize)? != u16::MAX {
                    at = *self.prefix.get(at as usize)?;
                }
                *self.suffix.get(at as usize)?
            } else {
                return None;
            };
            if let Some(prev) = previous
                && (next as usize) < MAX_CODE
            {
                if let (Some(pre), Some(suf)) = (
                    self.prefix.get_mut(next as usize),
                    self.suffix.get_mut(next as usize),
                ) {
                    *pre = prev;
                    *suf = first;
                }
                next += 1;
                if next == (1u16 << code_size) && code_size < 12 {
                    code_size += 1;
                }
            }
            // The string for `code`, collected suffix-first off
            // the stack and emitted in reverse. The KwKwK case
            // (code is the entry just added) is the previous
            // string plus its first symbol, also pushed reversed.
            // After the entry above was added, `next` has moved
            // past `code` even in the KwKwK case, and walking
            // `code`'s chain (through the new entry) spells the
            // string out, so no special case is needed here.
            let mut at = code;
            let mut deep = 0usize;
            loop {
                *self.stack.get_mut(deep)? = *self.suffix.get(at as usize)?;
                deep += 1;
                let pre = *self.prefix.get(at as usize)?;
                if pre == u16::MAX {
                    break;
                }
                at = pre;
            }
            let string: &[u8] = self.stack.get(..deep)?;
            let mut reversed = string.iter().rev();
            let mut emit = |index: u8, emitted: &mut usize| {
                if *emitted < total && Some(index) != transparent {
                    let row = y as usize + row_of(*emitted / w as usize);
                    let col = x as usize + *emitted % w as usize;
                    if let Some(slot) = self.canvas.get_mut(row * width + col) {
                        *slot = pack565(self.palette[index as usize]);
                    }
                }
                *emitted += 1;
            };
            for &index in &mut reversed {
                emit(index, &mut emitted);
            }
            previous = Some(code);
            if emitted >= total {
                done = true;
                break;
            }
        }
        done.then_some(())
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::{Gif, pack565};

    const RICK: &[u8] = include_bytes!("../../../../fixtures/esp32s3/rick-roll-rick-ashley.gif");

    #[test]
    fn decodes_every_frame_and_loops() {
        // The asset is the 160x190 resize of the 220x261 original
        // (backed up outside the repo): `magick -resize 160x190
        // -layers Optimize`, 23 frames at 100 ms.
        let mut gif = Gif::new(RICK).expect("a gif");
        assert_eq!(gif.size(), (160, 190));
        let mut seen = [false; 23];
        for frame in 0..24 {
            let delay = gif.next_frame().expect("a frame");
            assert_eq!(delay, 10, "frame {frame}");
            seen[frame % 23] = true;
            let at = |x: usize, y: usize| gif.pixels()[y * 160 + x];
            if frame % 23 == 0 {
                assert_eq!(at(0, 0), pack565([205, 211, 241]), "frame {frame} corner");
                assert_eq!(at(10, 10), pack565([226, 230, 250]), "frame {frame}");
                assert_eq!(at(159, 189), pack565([195, 186, 203]), "frame {frame}");
            }
            // These move between frames: compositing is live.
            if frame == 0 {
                assert_eq!(at(80, 95), pack565([151, 136, 135]));
                assert_eq!(at(44, 140), pack565([186, 174, 185]));
            }
            if frame == 5 {
                assert_eq!(at(80, 95), pack565([135, 121, 119]));
                assert_eq!(at(44, 140), pack565([52, 33, 11]));
            }
            if frame == 14 {
                assert_eq!(at(80, 95), pack565([167, 151, 152]));
            }
            if frame == 22 {
                assert_eq!(at(80, 95), pack565([167, 151, 152]));
                assert_eq!(at(44, 140), pack565([42, 28, 5]));
            }
        }
        assert!(seen.iter().all(|&frame| frame), "all 23 frames decoded");
    }

    #[test]
    fn rejects_non_gif_data() {
        assert!(Gif::new(b"not a gif at all").is_none());
        assert!(Gif::new(b"GIF89a").is_none());
    }

    #[test]
    fn a_frameless_gif_ends_the_stream() {
        // Header, palette and trailer, and no frame: looping
        // back to the trailer must not spin forever.
        let mut data = Vec::new();
        data.extend_from_slice(b"GIF89a");
        data.extend_from_slice(&[2, 0, 3, 0, 0x82, 0, 0]);
        data.extend_from_slice(&[0; 24]);
        data.push(0x3B);
        if let Some(mut gif) = Gif::new(&data) {
            assert_eq!(gif.next_frame(), None);
        }
    }

    #[test]
    fn an_interlaced_frame_lands_on_its_rows() {
        // A hand-encoded 2x3 interlaced GIF (rows transmitted
        // 0, 2, 1): red/green, blue/white, yellow/black.
        const TINY: &[u8] = &[
            71, 73, 70, 56, 57, 97, 2, 0, 3, 0, 130, 0, 0, 0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0,
            255, 255, 255, 255, 255, 255, 0, 0, 0, 0, 128, 128, 128, 44, 0, 0, 0, 0, 2, 0, 3, 0,
            64, 3, 4, 24, 82, 48, 148, 0, 59,
        ];
        let mut gif = Gif::new(TINY).expect("a gif");
        assert!(gif.next_frame().is_some(), "the frame decodes");
        let rows = [
            [pack565([255, 0, 0]), pack565([0, 255, 0])],
            [pack565([0, 0, 255]), pack565([255, 255, 255])],
            [pack565([255, 255, 0]), pack565([0, 0, 0])],
        ];
        for (y, row) in rows.iter().enumerate() {
            for (x, want) in row.iter().enumerate() {
                assert_eq!(gif.pixels()[y * 2 + x], *want, "pixel {x},{y}");
            }
        }
    }
}
