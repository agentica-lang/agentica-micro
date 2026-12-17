//! `Bytes.decode` and `String.encode` (`vm/text_codec.c`).

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use micro_value::{Map, Value};

use crate::{HEAP, Outcome, WRONG};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Codec {
    BytesDecode,
    StringEncode,
}

pub(crate) fn link(key: &str, arity: u32) -> Option<Codec> {
    Some(match (key, arity) {
        ("Bytes.decode", 2) => Codec::BytesDecode,
        ("String.encode", 2) => Codec::StringEncode,
        _ => return None,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Utf8,
    Utf16,
    Utf16Le,
    Utf16Be,
    Utf32,
    Utf32Le,
    Utf32Be,
    Ascii,
    Latin1,
    Latin9,
    Cp1252,
}

impl Kind {
    const fn name(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf16 => "UTF-16",
            Self::Utf16Le => "UTF-16LE",
            Self::Utf16Be => "UTF-16BE",
            Self::Utf32 => "UTF-32",
            Self::Utf32Le => "UTF-32LE",
            Self::Utf32Be => "UTF-32BE",
            Self::Ascii => "ASCII",
            Self::Latin1 => "Latin-1",
            Self::Latin9 => "ISO-8859-15",
            Self::Cp1252 => "Windows-1252",
        }
    }

    const fn is_byte(self) -> bool {
        matches!(
            self,
            Self::Ascii | Self::Latin1 | Self::Latin9 | Self::Cp1252
        )
    }

    const fn is_wide(self) -> bool {
        matches!(self, Self::Utf32 | Self::Utf32Le | Self::Utf32Be)
    }
}

const CP1252_HIGH: [u16; 32] = [
    0x20AC, 0, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039,
    0x0152, 0, 0x017D, 0, 0, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x02DC,
    0x2122, 0x0161, 0x203A, 0x0153, 0, 0x017E, 0x0178,
];

const LATIN9_CHANGES: [(u8, u16); 8] = [
    (0xA4, 0x20AC),
    (0xA6, 0x0160),
    (0xA8, 0x0161),
    (0xB4, 0x017D),
    (0xB8, 0x017E),
    (0xBC, 0x0152),
    (0xBD, 0x0153),
    (0xBE, 0x0178),
];

fn find_codec(name: &str) -> Option<Kind> {
    let bytes = name.as_bytes();
    if bytes.len() > 15 {
        return None;
    }
    let mut key = [0u8; 16];
    for (dst, &src) in key.iter_mut().zip(bytes.iter()) {
        *dst = if src == b'_' {
            b'-'
        } else {
            src.to_ascii_lowercase()
        };
    }
    let norm = key.get(..bytes.len()).unwrap_or_default();
    Some(match norm {
        b"utf-8" | b"utf8" => Kind::Utf8,
        b"utf-16" | b"utf16" => Kind::Utf16,
        b"utf-16le" | b"utf-16-le" => Kind::Utf16Le,
        b"utf-16be" | b"utf-16-be" => Kind::Utf16Be,
        b"utf-32" | b"utf32" => Kind::Utf32,
        b"utf-32le" | b"utf-32-le" => Kind::Utf32Le,
        b"utf-32be" | b"utf-32-be" => Kind::Utf32Be,
        b"ascii" | b"us-ascii" => Kind::Ascii,
        b"latin-1" | b"latin1" | b"iso-8859-1" | b"iso8859-1" | b"l1" | b"cp819" => Kind::Latin1,
        b"iso-8859-15" | b"iso8859-15" | b"latin9" | b"l9" => Kind::Latin9,
        b"cp1252" | b"windows-1252" => Kind::Cp1252,
        _ => return None,
    })
}

fn unknown_codec(name: &str) -> Outcome {
    let mut text = String::new();
    let suffix = "; the agentica-lang/charset package reads the encodings not built in";
    let prefix = "unknown encoding ";
    if text
        .try_reserve_exact(
            prefix
                .len()
                .saturating_add(name.len().saturating_mul(6))
                .saturating_add(2)
                .saturating_add(suffix.len()),
        )
        .is_err()
        || write!(text, "{prefix}").is_err()
        || micro_value::write_quoted(&mut text, name).is_err()
        || write!(text, "{suffix}").is_err()
    {
        return HEAP;
    }
    match Value::try_owned_string(text) {
        Ok(msg) => Outcome::ErrorResult("argument", msg),
        Err(_) => HEAP,
    }
}

fn decode_error(encoding: &str, at: usize) -> Outcome {
    let mut text = String::new();
    let mut byte_str = String::new();
    if byte_str.try_reserve(24).is_err() || write!(byte_str, "{at}").is_err() {
        return HEAP;
    }
    let need = "invalid "
        .len()
        .saturating_add(encoding.len())
        .saturating_add(" at byte ".len())
        .saturating_add(byte_str.len());
    if text.try_reserve_exact(need).is_err()
        || write!(text, "invalid {encoding} at byte {byte_str}").is_err()
    {
        return HEAP;
    }
    let Ok(message) = Value::try_owned_string(text) else {
        return HEAP;
    };
    let Ok(key) = Value::try_string("byte") else {
        return HEAP;
    };
    let Ok(val) = Value::try_owned_string(byte_str) else {
        return HEAP;
    };
    let Ok(map) = Map::try_build([(key, val)].into_iter()) else {
        return HEAP;
    };
    let Ok(details) = Value::try_map(map) else {
        return HEAP;
    };
    Outcome::ErrorResultWithDetails("text.encoding", message, details)
}

fn byte_to_char(kind: Kind, byte: u8) -> Option<char> {
    if byte < 0x80 || kind == Kind::Latin1 {
        return Some(char::from(byte));
    }
    if kind == Kind::Ascii {
        return None;
    }
    if kind == Kind::Cp1252 {
        if byte >= 0xA0 {
            return Some(char::from(byte));
        }
        let cp = CP1252_HIGH
            .get(usize::from(byte.saturating_sub(0x80)))
            .copied()
            .unwrap_or(0);
        return (cp != 0).then(|| char::from_u32(u32::from(cp))).flatten();
    }
    for &(b, cp) in &LATIN9_CHANGES {
        if b == byte {
            return char::from_u32(u32::from(cp));
        }
    }
    Some(char::from(byte))
}

fn char_to_byte(kind: Kind, ch: char) -> Option<u8> {
    let cp = u32::from(ch);
    if cp < 0x80 {
        return u8::try_from(cp).ok();
    }
    if kind == Kind::Ascii {
        return None;
    }
    if kind == Kind::Latin1 {
        return u8::try_from(cp).ok();
    }
    if kind == Kind::Cp1252 {
        if (0xA0..0x100).contains(&cp) {
            return u8::try_from(cp).ok();
        }
        for (idx, &high) in CP1252_HIGH.iter().enumerate() {
            if high != 0 && u32::from(high) == cp {
                return u8::try_from(0x80usize.saturating_add(idx)).ok();
            }
        }
        return None;
    }
    for &(b, c) in &LATIN9_CHANGES {
        if u32::from(c) == cp {
            return Some(b);
        }
        if u32::from(b) == cp {
            return None;
        }
    }
    u8::try_from(cp).ok()
}

struct UnitReader {
    width: usize,
    little: bool,
    start: usize,
}

impl UnitReader {
    fn new(kind: Kind, data: &[u8]) -> Self {
        let mut r = Self {
            width: if kind.is_wide() { 4 } else { 2 },
            little: matches!(kind, Kind::Utf16Le | Kind::Utf32Le),
            start: 0,
        };
        if kind == Kind::Utf16
            && let (Some(&b0), Some(&b1)) = (data.first(), data.get(1))
            && ((b0 == 0xFE && b1 == 0xFF) || (b0 == 0xFF && b1 == 0xFE))
        {
            r.little = b0 == 0xFF;
            r.start = 2;
        } else if kind == Kind::Utf32 && data.len() >= 4 {
            let head = data.get(..4).unwrap_or_default();
            if head == [0x00, 0x00, 0xFE, 0xFF] {
                r.little = false;
                r.start = 4;
            } else if head == [0xFF, 0xFE, 0x00, 0x00] {
                r.little = true;
                r.start = 4;
            }
        }
        r
    }

    fn read_u16(&self, slice: &[u8]) -> Option<u16> {
        let bytes: [u8; 2] = slice.get(..2)?.try_into().ok()?;
        Some(if self.little {
            u16::from_le_bytes(bytes)
        } else {
            u16::from_be_bytes(bytes)
        })
    }

    fn read_u32(&self, slice: &[u8]) -> Option<u32> {
        let bytes: [u8; 4] = slice.get(..4)?.try_into().ok()?;
        Some(if self.little {
            u32::from_le_bytes(bytes)
        } else {
            u32::from_be_bytes(bytes)
        })
    }

    fn next_char(&self, data: &[u8], at: &mut usize) -> Option<char> {
        let rest = data.get(*at..)?;
        if self.width == 4 {
            let u = self.read_u32(rest)?;
            let ch = char::from_u32(u)?;
            *at = at.saturating_add(4);
            return Some(ch);
        }
        let u = self.read_u16(rest)?;
        if (0xD800..=0xDFFF).contains(&u) {
            if u >= 0xDC00 {
                return None;
            }
            let low = self.read_u16(rest.get(2..)?)?;
            if !(0xDC00..=0xDFFF).contains(&low) {
                return None;
            }
            let cp = 0x10000u32
                .saturating_add(u32::from(u.saturating_sub(0xD800)) << 10)
                .saturating_add(u32::from(low.saturating_sub(0xDC00)));
            let ch = char::from_u32(cp)?;
            *at = at.saturating_add(4);
            Some(ch)
        } else {
            let ch = char::from_u32(u32::from(u))?;
            *at = at.saturating_add(2);
            Some(ch)
        }
    }
}

#[allow(clippy::disallowed_methods, reason = "exact capacity reserved")]
fn decode(bytes: &[u8], kind: Kind) -> Outcome {
    if kind == Kind::Utf8 {
        return match core::str::from_utf8(bytes) {
            Ok(s) => match Value::try_string(s) {
                Ok(v) => match Value::try_result(true, v) {
                    Ok(r) => Outcome::Done(r),
                    Err(_) => HEAP,
                },
                Err(_) => HEAP,
            },
            Err(err) => decode_error("UTF-8", err.valid_up_to()),
        };
    }

    if kind.is_byte() {
        let mut out = String::new();
        if out.try_reserve(bytes.len()).is_err() {
            return HEAP;
        }
        for (at, &b) in bytes.iter().enumerate() {
            let Some(ch) = byte_to_char(kind, b) else {
                return decode_error(kind.name(), at);
            };
            if out.try_reserve(ch.len_utf8()).is_err() {
                return HEAP;
            }
            out.push(ch);
        }
        return match Value::try_owned_string(out) {
            Ok(v) => match Value::try_result(true, v) {
                Ok(r) => Outcome::Done(r),
                Err(_) => HEAP,
            },
            Err(_) => HEAP,
        };
    }

    let reader = UnitReader::new(kind, bytes);
    let mut at = reader.start;
    let mut out = String::new();
    while at < bytes.len() {
        let Some(ch) = reader.next_char(bytes, &mut at) else {
            return decode_error(kind.name(), at);
        };
        if out.try_reserve(ch.len_utf8()).is_err() {
            return HEAP;
        }
        out.push(ch);
    }
    match Value::try_owned_string(out) {
        Ok(v) => match Value::try_result(true, v) {
            Ok(r) => Outcome::Done(r),
            Err(_) => HEAP,
        },
        Err(_) => HEAP,
    }
}

#[allow(clippy::disallowed_methods, reason = "exact capacity reserved")]
fn encode(s: &str, kind: Kind) -> Outcome {
    if kind == Kind::Utf8 {
        return match Value::try_bytes(s.as_bytes()) {
            Ok(v) => match Value::try_result(true, v) {
                Ok(r) => Outcome::Done(r),
                Err(_) => HEAP,
            },
            Err(_) => HEAP,
        };
    }

    if kind.is_byte() {
        if s.is_ascii() {
            return match Value::try_bytes(s.as_bytes()) {
                Ok(v) => match Value::try_result(true, v) {
                    Ok(r) => Outcome::Done(r),
                    Err(_) => HEAP,
                },
                Err(_) => HEAP,
            };
        }
        let mut out = Vec::new();
        if out.try_reserve_exact(s.chars().count()).is_err() {
            return HEAP;
        }
        for (index, ch) in s.chars().enumerate() {
            let Some(b) = char_to_byte(kind, ch) else {
                let mut text = String::new();
                if text.try_reserve(96).is_err()
                    || write!(
                        text,
                        "cannot encode U+{:04X} in {} at index {index}",
                        u32::from(ch),
                        kind.name()
                    )
                    .is_err()
                {
                    return HEAP;
                }
                return match Value::try_owned_string(text) {
                    Ok(msg) => Outcome::ErrorResult("text.encoding", msg),
                    Err(_) => HEAP,
                };
            };
            out.push(b);
        }
        return match Value::try_bytes(&out) {
            Ok(v) => match Value::try_result(true, v) {
                Ok(r) => Outcome::Done(r),
                Err(_) => HEAP,
            },
            Err(_) => HEAP,
        };
    }

    let wide = kind.is_wide();
    let little = matches!(kind, Kind::Utf16Le | Kind::Utf32Le);
    let mark = matches!(kind, Kind::Utf16 | Kind::Utf32);
    let width = if wide { 4usize } else { 2usize };
    let mut out = Vec::new();
    let est = s
        .chars()
        .count()
        .saturating_add(usize::from(mark))
        .saturating_mul(width);
    if out.try_reserve(est).is_err() {
        return HEAP;
    }
    let push_u16 = |buf: &mut Vec<u8>, u: u16| -> Result<(), ()> {
        buf.try_reserve(2).map_err(|_| ())?;
        let bytes = if little {
            u.to_le_bytes()
        } else {
            u.to_be_bytes()
        };
        buf.extend_from_slice(&bytes);
        Ok(())
    };
    let push_u32 = |buf: &mut Vec<u8>, u: u32| -> Result<(), ()> {
        buf.try_reserve(4).map_err(|_| ())?;
        let bytes = if little {
            u.to_le_bytes()
        } else {
            u.to_be_bytes()
        };
        buf.extend_from_slice(&bytes);
        Ok(())
    };

    if mark {
        let ok = if wide {
            push_u32(&mut out, 0xFEFF)
        } else {
            push_u16(&mut out, 0xFEFF)
        };
        if ok.is_err() {
            return HEAP;
        }
    }
    for ch in s.chars() {
        let cp = u32::from(ch);
        if wide {
            if push_u32(&mut out, cp).is_err() {
                return HEAP;
            }
        } else if cp >= 0x10000 {
            let adj = cp.saturating_sub(0x10000);
            let hi = u16::try_from(0xD800u32.saturating_add(adj >> 10)).unwrap_or(0);
            let lo = u16::try_from(0xDC00u32.saturating_add(adj & 0x3FF)).unwrap_or(0);
            if push_u16(&mut out, hi).is_err() || push_u16(&mut out, lo).is_err() {
                return HEAP;
            }
        } else {
            let u = u16::try_from(cp).unwrap_or(0);
            if push_u16(&mut out, u).is_err() {
                return HEAP;
            }
        }
    }
    match Value::try_bytes(&out) {
        Ok(v) => match Value::try_result(true, v) {
            Ok(r) => Outcome::Done(r),
            Err(_) => HEAP,
        },
        Err(_) => HEAP,
    }
}

pub fn call(entry: Codec, args: &[Value]) -> Outcome {
    match entry {
        Codec::BytesDecode => {
            let [bytes_val, enc_val] = args else {
                return WRONG;
            };
            let Some(bytes) = bytes_val.as_bytes() else {
                return WRONG;
            };
            let Some(enc) = enc_val.as_str() else {
                return WRONG;
            };
            let Some(kind) = find_codec(enc) else {
                return unknown_codec(enc);
            };
            decode(bytes, kind)
        }
        Codec::StringEncode => {
            let [str_val, enc_val] = args else {
                return WRONG;
            };
            let Some(s) = str_val.as_str() else {
                return WRONG;
            };
            let Some(enc) = enc_val.as_str() else {
                return WRONG;
            };
            let Some(kind) = find_codec(enc) else {
                return unknown_codec(enc);
            };
            encode(s, kind)
        }
    }
}
