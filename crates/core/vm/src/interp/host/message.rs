//! The flat form of a message between two VMs that run the same program: one
//! tag byte for each value, then its number, its length or its type's index in
//! the program, then what it holds. It has no pointer and no name.

use alloc::vec::Vec;
use micro_diag::Code;
use micro_value::Value;

use super::tree::{Shape, push};
use super::{BAD, HEAP, Turn, V, Vm};

const INT: u8 = 0;
const FLOAT: u8 = 1;
const FALSE: u8 = 2;
const TRUE: u8 = 3;
const VOID: u8 = 4;
const STRING: u8 = 5;
const BYTES: u8 = 6;
const LIST: u8 = 7;
const MAP: u8 = 8;
const STRUCT: u8 = 9;
const VARIANT: u8 = 10;
const ERROR: u8 = 11;
const OK: u8 = 12;

/// The flat form as it grows, up to `max` bytes.
struct Writer {
    out: Vec<u8>,
    max: usize,
    /// It went past `max`: what is there is not whole.
    over: bool,
}

impl Writer {
    fn put(&mut self, bytes: &[u8]) -> Result<(), Code> {
        self.over |= bytes.len() > self.max.saturating_sub(self.out.len());
        if !self.over {
            self.out.try_reserve(bytes.len()).map_err(|_| HEAP)?;
            self.out.extend_from_slice(bytes);
        }
        Ok(())
    }

    /// A tag and a number in LEB128: 7 bits a byte, the low ones first.
    fn head(&mut self, tag: u8, mut n: u64) -> Result<(), Code> {
        let mut bytes = [tag; 11];
        let mut len = 1usize;
        for slot in bytes.iter_mut().skip(1) {
            let more = n > 0x7f;
            *slot = n.to_le_bytes()[0] & 0x7f | if more { 0x80 } else { 0 };
            len = len.saturating_add(1);
            n >>= 7;
            if !more {
                break;
            }
        }
        self.put(bytes.get(..len).ok_or(BAD)?)
    }

    fn fits_children(&self, pending: usize, children: usize) -> bool {
        !self.over && pending.saturating_add(children) <= self.max.saturating_sub(self.out.len())
    }

    fn sized(&mut self, tag: u8, n: usize) -> Result<(), Code> {
        self.head(tag, u64::try_from(n).map_err(|_| BAD)?)
    }
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], Code> {
        let (taken, rest) = self.0.split_at_checked(n).ok_or(BAD)?;
        self.0 = rest;
        Ok(taken)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], Code> {
        self.take(N)?.try_into().map_err(|_| BAD)
    }

    fn number(&mut self) -> Result<u64, Code> {
        let mut n = 0u64;
        for shift in (0u32..64).step_by(7) {
            let [byte] = self.array()?;
            if shift == 63 && byte > 1 {
                return Err(BAD);
            }
            n |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Ok(n);
            }
        }
        Err(BAD)
    }

    fn size(&mut self) -> Result<usize, Code> {
        usize::try_from(self.number()?).map_err(|_| BAD)
    }
}

/// A value whose parts are still to come.
struct Open {
    shape: Shape,
    count: usize,
    left: usize,
}

impl Vm<'_> {
    pub(super) fn flatten(&mut self, start: usize, max: usize, turn: &mut Turn) -> Result<V, Code> {
        let mut out = Writer {
            out: Vec::new(),
            max,
            over: false,
        };
        let mut work = Vec::new();
        push(&mut work, self.state.registers.get(start).ok_or(BAD)?)?;
        while let Some(value) = work.pop() {
            turn.charge(1usize.saturating_add(value.byte_units()));
            if let Some(n) = value.as_int() {
                let zigzag = (n << 1) ^ (n >> 63);
                out.head(INT, u64::from_le_bytes(zigzag.to_le_bytes()))?;
            } else if let Some(x) = value.as_float() {
                out.put(&[FLOAT])?;
                out.put(&x.to_le_bytes())?;
            } else if let Some((ty, fields)) = value.as_struct() {
                out.head(STRUCT, ty.index().into())?;
                if !out.fits_children(work.len(), fields.len()) {
                    return Ok(V::MessageTooBig);
                }
                for field in fields.iter().rev() {
                    push(&mut work, field)?;
                }
            } else if let Some((ty, payload)) = value.as_variant() {
                out.head(VARIANT, ty.index().into())?;
                if !out.fits_children(work.len(), payload.len()) {
                    return Ok(V::MessageTooBig);
                }
                for item in payload.iter().rev() {
                    push(&mut work, item)?;
                }
            } else if let Some(list) = value.as_list() {
                out.sized(LIST, list.len())?;
                if !out.fits_children(work.len(), list.len()) {
                    return Ok(V::MessageTooBig);
                }
                for index in (0..list.len()).rev() {
                    push(&mut work, list.get(index).ok_or(BAD)?)?;
                }
            } else if let Some(text) = value.as_str() {
                out.sized(STRING, text.len())?;
                out.put(text.as_bytes())?;
            } else if let Some(bytes) = value.as_bytes() {
                out.sized(BYTES, bytes.len())?;
                out.put(bytes)?;
            } else if let Some(b) = value.as_bool() {
                out.put(&[if b { TRUE } else { FALSE }])?;
            } else if let Some(map) = value.as_map() {
                out.sized(MAP, map.len())?;
                if !out.fits_children(work.len(), map.len().saturating_mul(2)) {
                    return Ok(V::MessageTooBig);
                }
                for entry in map.entries().map_err(|_| HEAP)?.into_iter().rev() {
                    push(&mut work, entry.value())?;
                    push(&mut work, entry.key())?;
                }
            } else if let Some((ok, item)) = value.as_result() {
                out.put(&[if ok { OK } else { ERROR }])?;
                if !out.fits_children(work.len(), 1) {
                    return Ok(V::MessageTooBig);
                }
                push(&mut work, item)?;
            } else if value.is_void() {
                out.put(&[VOID])?;
            } else {
                self.note = Some("a message cannot hold a resource, a Float32 or a UInt64".into());
                return Err(BAD);
            }
            if out.over {
                return Ok(V::MessageTooBig);
            }
        }
        Ok(V::Message(out.out))
    }

    pub(super) fn rebuild(&self, bytes: &[u8], turn: &mut Turn) -> Result<Value, Code> {
        let mut from = Reader(bytes);
        let mut open: Vec<Open> = Vec::new();
        let mut values: Vec<Value> = Vec::new();
        loop {
            turn.charge(1);
            let heap = |_| HEAP;
            let [tag] = from.array()?;
            let value = match tag {
                INT => {
                    let n = from.number()?;
                    let sign = 0u64.wrapping_sub(n & 1);
                    Value::int(i64::from_le_bytes(((n >> 1) ^ sign).to_le_bytes()))
                }
                FLOAT => Value::float(f64::from_le_bytes(from.array()?)),
                FALSE | TRUE => Value::bool(tag == TRUE),
                VOID => Value::void(),
                STRING => {
                    let size = from.size()?;
                    let text = core::str::from_utf8(from.take(size)?).map_err(|_| BAD)?;
                    Value::try_string(text).map_err(heap)?
                }
                BYTES => {
                    let size = from.size()?;
                    Value::try_bytes(from.take(size)?).map_err(heap)?
                }
                _ => {
                    let (shape, count) = self.shape(tag, &mut from)?;
                    // Each value takes a byte or more, so this bounds the room
                    // that is asked for next.
                    if count > from.0.len() {
                        return Err(BAD);
                    }
                    if count > 0 {
                        values.try_reserve(count).map_err(heap)?;
                        let left = count;
                        push(&mut open, Open { shape, count, left })?;
                        continue;
                    }
                    self.build_host(shape, 0, values.drain(..0))?
                }
            };
            turn.charge(value.byte_units());
            push(&mut values, value)?;
            while let Some(parent) = open.last_mut() {
                parent.left = parent.left.saturating_sub(1);
                if parent.left > 0 {
                    break;
                }
                let Some(Open { shape, count, .. }) = open.pop() else {
                    return Err(BAD);
                };
                let start = values.len().checked_sub(count).ok_or(BAD)?;
                let value = self.build_host(shape, count, values.drain(start..))?;
                push(&mut values, value)?;
            }
            if open.is_empty() {
                let value = values.pop().ok_or(BAD)?;
                return if from.0.is_empty() {
                    Ok(value)
                } else {
                    Err(BAD)
                };
            }
        }
    }

    /// What a tag opens, and how many values it holds.
    fn shape(&self, tag: u8, from: &mut Reader<'_>) -> Result<(Shape, usize), Code> {
        Ok(match tag {
            LIST => (Shape::List, from.size()?),
            MAP => (Shape::Map, from.size()?.checked_mul(2).ok_or(BAD)?),
            ERROR | OK => (Shape::Result(tag == OK), 1),
            STRUCT => {
                let index = from.size()?;
                let record = self.program.structs.get(index).ok_or(BAD)?;
                (Shape::Struct(index), record.fields.len())
            }
            VARIANT => {
                let index = from.size()?;
                let variant = self.program.variants.get(index).ok_or(BAD)?;
                let arity = usize::try_from(variant.arity).map_err(|_| BAD)?;
                (Shape::Variant(index), arity)
            }
            _ => return Err(BAD),
        })
    }
}
