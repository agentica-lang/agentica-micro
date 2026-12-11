//! The quoted form of a String (2.3): the escapes of `agc_write_form`.

use core::cmp::Ordering;
use core::fmt::{self, Write};

use crate::print_ranges::{BLANK, JOINERS, RAW};

fn in_ranges(ranges: &[(u32, u32)], cp: u32) -> bool {
    ranges
        .binary_search_by(|&(low, high)| {
            if cp < low {
                Ordering::Greater
            } else if cp > high {
                Ordering::Less
            } else {
                Ordering::Equal
            }
        })
        .is_ok()
}

fn short_escape(c: char) -> Option<&'static str> {
    Some(match c {
        '\x07' => "\\a",
        '\x08' => "\\b",
        '\t' => "\\t",
        '\n' => "\\n",
        '\x0b' => "\\v",
        '\x0c' => "\\f",
        '\r' => "\\r",
        '\x1b' => "\\e",
        '"' => "\\\"",
        '\\' => "\\\\",
        _ => return None,
    })
}

/// A character prints raw if it is graphic; a joiner also prints raw right
/// after a raw character that is not blank; any other is `\uXXXX` or
/// `\UXXXXXXXX`, in upper case.
pub(crate) fn write_quoted(out: &mut impl Write, s: &str) -> fmt::Result {
    out.write_char('"')?;
    let mut join = false;
    for c in s.chars() {
        let cp = u32::from(c);
        if let Some(escape) = short_escape(c) {
            out.write_str(escape)?;
            join = false;
        } else if in_ranges(&RAW, cp) || (join && in_ranges(&JOINERS, cp)) {
            out.write_char(c)?;
            join = !in_ranges(&BLANK, cp);
        } else {
            if cp < 0x1_0000 {
                write!(out, "\\u{cp:04X}")?;
            } else {
                write!(out, "\\U{cp:08X}")?;
            }
            join = false;
        }
    }
    out.write_char('"')
}
