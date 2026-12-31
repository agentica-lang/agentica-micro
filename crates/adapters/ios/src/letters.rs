//! The numbers and the pixels of a text of Core Text (`app/main.m`) as
//! `micro-canvas` wants them.

use micro_canvas::letters::Measure;

/// How far a text goes, and the box of its letters around its start on the
/// baseline, where `bottom` is up from it.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct Bounds {
    pub left: f64,
    pub bottom: f64,
    pub width: f64,
    pub height: f64,
    pub advance: f64,
}

impl Bounds {
    /// `None` when a side is no number. One too large for the image keeps a
    /// size that has no room there.
    pub fn measure(self) -> Option<Measure> {
        let advance = self.advance as f32;
        if !advance.is_finite() {
            return None;
        }
        // The box of a blank text may have no place.
        if self.width <= 0.0 || self.height <= 0.0 {
            return Some(Measure {
                advance,
                ..Measure::default()
            });
        }
        // The soft edge of a letter may be out of its box.
        let (left, right) = (
            self.left.floor() - 1.0,
            (self.left + self.width).ceil() + 1.0,
        );
        let (top, bottom) = (
            (-self.bottom - self.height).floor() - 1.0,
            (-self.bottom).ceil() + 1.0,
        );
        let (width, height) = (right - left, bottom - top);
        (width.is_finite() && height.is_finite()).then_some(Measure {
            left: left as i32,
            top: top as i32,
            width: width as usize,
            height: height as usize,
            advance,
        })
    }
}

/// Core Graphics multiplies the colors with the alpha, and the image has them
/// without it.
pub fn divide_by_alpha(pixels: &mut [u32]) {
    for pixel in pixels {
        let [blue, green, red, alpha] = pixel.to_le_bytes();
        if alpha == 0 {
            *pixel = 0;
            continue;
        }
        let whole = |color: u8| {
            let (color, alpha) = (u32::from(color), u32::from(alpha));
            ((color * 255 + alpha / 2) / alpha).min(255) as u8
        };
        *pixel = u32::from_le_bytes([whole(blue), whole(green), whole(red), alpha]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_box_of_a_text_goes_to_whole_pixels() {
        let measured = |[left, bottom, width, height, advance]: [f64; 5]| {
            let bounds = Bounds {
                left,
                bottom,
                width,
                height,
                advance,
            };
            let measure = bounds.measure()?;
            let sides = [measure.width, measure.height];
            Some((measure.left, measure.top, sides, measure.advance))
        };
        let inf = f64::INFINITY;
        let rows = [
            // Below the baseline and before its start, and from there on.
            (
                [-0.5, -2.5, 10.0, 12.0, 9.5],
                Some((-2, -11, [13, 15], 9.5)),
            ),
            ([1.0, 0.0, 4.0, 7.0, 6.0], Some((0, -8, [6, 9], 6.0))),
            ([inf, inf, 0.0, 0.0, 30.25], Some((0, 0, [0, 0], 30.25))),
            ([0.0; 5], Some((0, 0, [0, 0], 0.0))),
            ([0.0, 0.0, inf, 1.0, 1.0], None),
            ([0.0, f64::NAN, 1.0, 1.0, 1.0], None),
            ([0.0, 0.0, 1.0, 1.0, 1e300], None),
        ];
        for (bounds, expected) in rows {
            assert_eq!(measured(bounds), expected, "{bounds:?}");
        }
        let (_, _, sides, _) = measured([0.0, 0.0, 1e30, 1e30, 1e30]).unwrap();
        assert_eq!(sides, [usize::MAX; 2]);
    }

    #[test]
    fn a_soft_pixel_has_its_whole_color() {
        let mut white: Vec<u32> = (0..=255).map(|alpha| alpha * 0x0101_0101).collect();
        divide_by_alpha(&mut white);
        assert_eq!(white[0], 0);
        for (alpha, pixel) in (1u32..).zip(&white[1..]) {
            assert_eq!(*pixel, alpha << 24 | 0xFF_FFFF);
        }
        let mut soft = [0xFF12_3456, 0x8080_4000, 0x80FF_0000];
        divide_by_alpha(&mut soft);
        assert_eq!(soft, [0xFF12_3456, 0x80FF_8000, 0x80FF_0000]);
    }
}
