use alloc::collections::TryReserveError;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::{self, Write};

use crate::drop::{DropNode, drop_pending, holders};
use crate::float_text::write_float;
use crate::json::JsonNode;
use crate::json_encode::{EncodeJsonError, write_json};
use crate::list::List;
use crate::map::Map;
use crate::object::{EnumVal, StructVal};
use crate::quote::write_quoted;
use crate::result::ResultVal;
use crate::walk::{self, DebugError};

pub(crate) fn try_rc<T>(value: T) -> Result<Rc<T>, TryReserveError> {
    #[repr(C)]
    struct RcProbe<T>(usize, usize, T);

    Vec::<RcProbe<T>>::new().try_reserve_exact(1)?;
    // Probed above via Vec::<RcProbe<T>>::try_reserve_exact(1).
    #[allow(clippy::disallowed_methods)]
    Ok(Rc::new(value))
}

#[repr(C, align(8))]
struct AlignedWord([u8; 8]);

fn slice_probe_layout<T>(len: usize) -> (usize, bool) {
    let wide = align_of::<T>() > align_of::<usize>();
    let align = if wide {
        align_of::<AlignedWord>()
    } else {
        align_of::<usize>()
    };
    let header = size_of::<[usize; 2]>().next_multiple_of(align);
    (
        header.saturating_add(size_of::<T>().saturating_mul(len)),
        wide,
    )
}

pub(crate) fn probe_rc_slice<T>(len: usize) -> Result<(), TryReserveError> {
    let (bytes, wide) = slice_probe_layout::<T>(len);
    if wide {
        Vec::<AlignedWord>::new().try_reserve_exact(bytes.div_ceil(size_of::<AlignedWord>()))?;
    } else {
        Vec::<usize>::new().try_reserve_exact(bytes.div_ceil(size_of::<usize>()))?;
    }
    Ok(())
}

#[derive(Debug, Clone)]
pub(crate) enum Repr {
    UInt64(u64),
    Float32(f32),
    Int(i64),
    Float(f64),
    Bool(bool),
    Nil,
    Void,
    #[cfg_attr(not(any(test, feature = "testkit")), allow(dead_code))]
    String(Rc<str>),
    /// The text and its length in characters, counted once when the text is
    /// made, so `length` is not a walk and an ASCII text indexes by byte.
    OwnedString(Rc<String>, usize),
    Bytes(Rc<Vec<u8>>),
    List(Rc<DropNode<List>>),
    Map(Rc<DropNode<Map>>),
    Set(Rc<DropNode<Map>>),
    Range {
        start: i64,
        end: i64,
        exclusive: bool,
    },
    Fn(Rc<DropNode<Closure>>),
    Struct(Rc<DropNode<StructVal>>),
    Enum(Rc<DropNode<EnumVal>>),
    Result(Rc<DropNode<ResultVal>>),
    Json(Rc<DropNode<JsonNode>>),
    Task(Rc<crate::task::Token>),
    TaskRef(crate::task::TaskRef),
    Channel(Rc<crate::channel::Token>),
    Resource(Rc<crate::resource::Token>),
}

/// A function value: a function of the file and the values it captured, a
/// snapshot taken by `CLOSURE`.
#[derive(Debug)]
pub(crate) struct Closure {
    pub(crate) function: u32,
    pub(crate) captures: Vec<Value>,
}

/// A value of the language. Immutable, and shared by counting: a clone of a
/// String is a count.
#[derive(Debug)]
#[cfg_attr(not(feature = "profile"), derive(Clone))]
pub struct Value(pub(crate) Repr);

/// The kinds that arithmetic makes, which hold no count.
#[derive(Debug, Clone, Copy)]
pub enum Scalar {
    Int(i64),
    Float(f64),
    Bool(bool),
}

impl From<Scalar> for Value {
    fn from(scalar: Scalar) -> Self {
        match scalar {
            Scalar::Int(n) => Self::int(n),
            Scalar::Float(x) => Self::float(x),
            Scalar::Bool(b) => Self::bool(b),
        }
    }
}

// 24 bytes: a Range's two Int and its flag, on 64-bit and 32-bit targets.
// A String's pointer and count fit inside that.
const _: () = assert!(size_of::<Value>() == 24);

impl Value {
    /// The value when it is one of the kinds of arithmetic.
    #[inline(always)]
    pub fn scalar(&self) -> Option<Scalar> {
        match self.0 {
            Repr::Int(n) => Some(Scalar::Int(n)),
            Repr::Float(x) => Some(Scalar::Float(x)),
            Repr::Bool(b) => Some(Scalar::Bool(b)),
            _ => None,
        }
    }

    /// Puts a scalar here. In place of one of its kind it is one write: there
    /// is nothing to let go.
    #[inline(always)]
    pub fn put_scalar(&mut self, scalar: Scalar) {
        if cfg!(feature = "profile") {
            // Counted as the drop that it is.
            *self = scalar.into();
            return;
        }
        match (&mut self.0, scalar) {
            (Repr::Int(old), Scalar::Int(n)) => *old = n,
            (Repr::Float(old), Scalar::Float(x)) => *old = x,
            (Repr::Bool(old), Scalar::Bool(b)) => *old = b,
            (_, Scalar::Int(n)) => self.become_int(n),
            (_, Scalar::Float(x)) => self.become_float(x),
            (_, Scalar::Bool(b)) => self.become_bool(b),
        }
    }

    /// Whether this is of a kind that holds no count.
    #[inline(always)]
    fn is_plain(&self) -> bool {
        matches!(
            self.0,
            Repr::UInt64(_)
                | Repr::Float32(_)
                | Repr::Int(_)
                | Repr::Float(_)
                | Repr::Bool(_)
                | Repr::Nil
                | Repr::Void
        )
    }

    /// Lets go of what this holds. A plain value stays as it is.
    #[inline(always)]
    pub fn release(&mut self) {
        if !self.is_plain() {
            *self = Self::nil();
        }
    }

    /// `*self = value`. What holds no count is let go with no drop to run.
    #[inline]
    pub fn store(&mut self, value: Value) {
        if self.is_plain() && !cfg!(feature = "profile") {
            core::mem::forget(core::mem::replace(self, value));
        } else {
            *self = value;
        }
    }

    // One for each kind, so that the scalar stays in a machine register.
    #[inline(never)]
    fn become_int(&mut self, n: i64) {
        self.store(Self::int(n));
    }

    #[inline(never)]
    fn become_float(&mut self, x: f64) {
        self.store(Self::float(x));
    }

    #[inline(never)]
    fn become_bool(&mut self, b: bool) {
        self.store(Self::bool(b));
    }

    pub fn int(n: i64) -> Self {
        Self(Repr::Int(n))
    }

    pub fn float(x: f64) -> Self {
        Self(Repr::Float(x))
    }

    pub fn bool(b: bool) -> Self {
        Self(Repr::Bool(b))
    }

    pub fn nil() -> Self {
        Self(Repr::Nil)
    }

    pub fn void() -> Self {
        Self(Repr::Void)
    }

    #[cfg(any(test, feature = "testkit"))]
    pub fn string(s: impl Into<Rc<str>>) -> Self {
        Self(Repr::String(s.into()))
    }

    pub fn try_string(s: &str) -> Result<Self, TryReserveError> {
        let mut owned = String::new();
        owned.try_reserve_exact(s.len())?;
        owned.push_str(s);
        Self::try_owned_string(owned)
    }

    pub fn try_owned_string(text: String) -> Result<Self, TryReserveError> {
        let chars = text.chars().count();
        Self::try_owned_text(text, chars)
    }

    /// A String whose length in characters the caller already knows, as
    /// for a slice or a concatenation, so the text is not walked again.
    pub fn try_owned_text(text: String, chars: usize) -> Result<Self, TryReserveError> {
        debug_assert_eq!(chars, text.chars().count());
        Ok(Self(Repr::OwnedString(try_rc(text)?, chars)))
    }

    /// [`Value::try_string`] with the length in characters known.
    pub fn try_string_of(s: &str, chars: usize) -> Result<Self, TryReserveError> {
        let mut owned = String::new();
        owned.try_reserve_exact(s.len())?;
        owned.push_str(s);
        Self::try_owned_text(owned, chars)
    }

    pub fn try_bytes(bytes: &[u8]) -> Result<Self, TryReserveError> {
        let mut data = Vec::new();
        data.try_reserve_exact(bytes.len())?;
        data.extend_from_slice(bytes);
        Self::try_owned_bytes(data)
    }

    pub fn try_owned_bytes(data: Vec<u8>) -> Result<Self, TryReserveError> {
        Ok(Self(Repr::Bytes(try_rc(data)?)))
    }

    pub fn as_bytes(&self) -> Option<&[u8]> {
        if let Repr::Bytes(data) = &self.0 {
            Some(data)
        } else {
            None
        }
    }

    pub fn uint64(n: u64) -> Self {
        Self(Repr::UInt64(n))
    }

    pub fn float32(n: f32) -> Self {
        Self(Repr::Float32(n))
    }

    pub fn as_uint64(&self) -> Option<u64> {
        if let Repr::UInt64(n) = self.0 {
            Some(n)
        } else {
            None
        }
    }

    pub fn as_float32(&self) -> Option<f32> {
        if let Repr::Float32(n) = self.0 {
            Some(n)
        } else {
            None
        }
    }

    #[cfg(any(test, feature = "testkit"))]
    #[allow(clippy::disallowed_methods)]
    pub fn list(list: List) -> Self {
        Self(Repr::List(Rc::new(DropNode::new(list))))
    }

    pub fn try_list(list: List) -> Result<Self, TryReserveError> {
        Ok(Self(Repr::List(try_rc(DropNode::new(list))?)))
    }

    #[cfg(any(test, feature = "testkit"))]
    #[allow(clippy::disallowed_methods)]
    pub fn map(map: Map) -> Self {
        Self(Repr::Map(Rc::new(DropNode::new(map))))
    }

    /// A Set is a `Map` whose values are all nil, under its own kind.
    pub fn try_map(map: Map) -> Result<Self, TryReserveError> {
        Ok(Self(Repr::Map(try_rc(DropNode::new(map))?)))
    }

    pub fn try_set(set: Map) -> Result<Self, TryReserveError> {
        Ok(Self(Repr::Set(try_rc(DropNode::new(set))?)))
    }

    #[cfg(any(test, feature = "testkit"))]
    #[allow(clippy::disallowed_methods)]
    pub fn set(set: Map) -> Self {
        Self(Repr::Set(Rc::new(DropNode::new(set))))
    }

    pub fn as_map(&self) -> Option<&Map> {
        match &self.0 {
            Repr::Map(map) => Some(map),
            _ => None,
        }
    }

    pub fn as_set(&self) -> Option<&Map> {
        match &self.0 {
            Repr::Set(set) => Some(set),
            _ => None,
        }
    }

    pub fn range(start: i64, end: i64, exclusive: bool) -> Self {
        Self(Repr::Range {
            start,
            end,
            exclusive,
        })
    }

    /// A function value holding `captures`, which are asked of the heap first.
    #[allow(
        clippy::disallowed_methods,
        reason = "room for the captures is reserved before extending"
    )]
    pub fn try_function(
        function: u32,
        captures: impl ExactSizeIterator<Item = Value>,
    ) -> Result<Self, TryReserveError> {
        let mut held = Vec::new();
        held.try_reserve_exact(captures.len())?;
        held.extend(captures);
        Ok(Self(Repr::Fn(try_rc(DropNode::new(Closure {
            function,
            captures: held,
        }))?)))
    }

    /// The function of a function value and the values it holds.
    pub fn as_function(&self) -> Option<(u32, &[Value])> {
        match &self.0 {
            Repr::Fn(f) => Some((f.function, &f.captures)),
            _ => None,
        }
    }

    /// The first and the last included value of a range, `None` when it is
    /// empty (`agc_range_bounds`). `None` as well for another kind of value;
    /// use `is_range` to tell them apart.
    pub fn range_bounds(&self) -> Option<(i64, i64)> {
        match self.0 {
            Repr::Range {
                start,
                end,
                exclusive: true,
            } => (start < end).then(|| (start, end.wrapping_sub(1))),
            Repr::Range { start, end, .. } => (start <= end).then_some((start, end)),
            _ => None,
        }
    }

    /// The ends of a range as written, whatever its kind and whether it is
    /// empty; `None` for another kind of value.
    pub fn range_ends(&self) -> Option<(i64, i64)> {
        match self.0 {
            Repr::Range { start, end, .. } => Some((start, end)),
            _ => None,
        }
    }

    pub fn is_range(&self) -> bool {
        matches!(self.0, Repr::Range { .. })
    }

    pub fn as_int(&self) -> Option<i64> {
        match self.0 {
            Repr::Int(n) => Some(n),
            _ => None,
        }
    }

    pub fn as_float(&self) -> Option<f64> {
        match self.0 {
            Repr::Float(x) => Some(x),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self.0 {
            Repr::Bool(b) => Some(b),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match &self.0 {
            Repr::String(s) => Some(s),
            Repr::OwnedString(s, _) => Some(s),
            _ => None,
        }
    }

    /// The length of a String in characters.
    pub fn chars(&self) -> Option<usize> {
        match &self.0 {
            Repr::String(s) => Some(s.chars().count()),
            Repr::OwnedString(_, chars) => Some(*chars),
            _ => None,
        }
    }

    pub fn as_list(&self) -> Option<&List> {
        match &self.0 {
            Repr::List(list) => Some(list),
            _ => None,
        }
    }

    pub fn is_nil(&self) -> bool {
        matches!(self.0, Repr::Nil)
    }

    pub fn is_void(&self) -> bool {
        matches!(self.0, Repr::Void)
    }

    /// `EQ` (18.4.3): Int, Float (NaN differs from itself, `0.0` equals
    /// `-0.0`), Bool, Nil (always equal), String (same bytes) and Range (both
    /// ends and the kind) of one kind.
    /// `None` for any other pair, which the interpreter makes an internal
    /// error. A list is one of them: `==` on lists is `Value.equal`.
    pub fn equal(&self, other: &Value) -> Option<bool> {
        match (&self.0, &other.0) {
            (Repr::UInt64(x), Repr::UInt64(y)) => Some(x == y),
            (Repr::Float32(x), Repr::Float32(y)) => Some(x == y),
            (Repr::Int(x), Repr::Int(y)) => Some(x == y),
            (Repr::Float(x), Repr::Float(y)) => Some(x == y),
            (Repr::Bool(x), Repr::Bool(y)) => Some(x == y),
            (Repr::Nil, Repr::Nil) => Some(true),
            (
                Repr::Range {
                    start: a,
                    end: b,
                    exclusive: c,
                },
                Repr::Range {
                    start: x,
                    end: y,
                    exclusive: z,
                },
            ) => Some(a == x && b == y && c == z),
            _ => Some(self.as_str()? == other.as_str()?),
        }
    }

    /// `SAME` (18.4.3): false when the kinds differ; a Float is the same as
    /// another by `eqv?` (NaN is the same as NaN, `0.0` is not the same as
    /// `-0.0`); other pairs as `equal`.
    pub fn same(&self, other: &Value) -> Option<bool> {
        if let (Some(x), Some(y)) = (self.as_str(), other.as_str()) {
            return Some(x == y);
        }
        match (&self.0, &other.0) {
            (Repr::Float32(x), Repr::Float32(y)) => {
                Some(x.to_bits() == y.to_bits() || (x.is_nan() && y.is_nan()))
            }
            (Repr::Float(x), Repr::Float(y)) => Some(if x.is_nan() {
                y.is_nan()
            } else {
                x == y && x.is_sign_negative() == y.is_sign_negative()
            }),
            (x, y) if core::mem::discriminant(x) != core::mem::discriminant(y) => Some(false),
            _ => self.equal(other),
        }
    }

    pub fn byte_units(&self) -> usize {
        match &self.0 {
            Repr::String(s) => s.len() / 64,
            Repr::OwnedString(s, _) => s.len() / 64,
            Repr::Bytes(b) => b.len() / 64,
            _ => 0,
        }
    }

    pub fn equality_units(&self, other: &Self) -> usize {
        match (&self.0, &other.0) {
            (Repr::String(a), Repr::String(b)) if Rc::ptr_eq(a, b) => 0,
            (Repr::OwnedString(a, _), Repr::OwnedString(b, _)) if Rc::ptr_eq(a, b) => 0,
            (Repr::Bytes(a), Repr::Bytes(b)) if Rc::ptr_eq(a, b) => 0,
            (Repr::Bytes(a), Repr::Bytes(b)) if a.len() == b.len() => self.byte_units(),
            _ => match (self.as_str(), other.as_str()) {
                (Some(a), Some(b)) if a.len() == b.len() => self.byte_units(),
                _ => 0,
            },
        }
    }

    pub fn text_units(&self, debug: bool, written: usize) -> usize {
        match &self.0 {
            Repr::String(_) | Repr::OwnedString(..) if debug => self.byte_units(),
            Repr::Struct(_) if !debug && self.is_error() => 0,
            Repr::List(_)
            | Repr::Map(_)
            | Repr::Set(_)
            | Repr::Struct(_)
            | Repr::Enum(_)
            | Repr::Result(_) => written / 64,
            Repr::Json(_) if !debug => written / 64,
            _ => 0,
        }
    }

    pub fn write_text(&self, out: &mut impl Write) -> fmt::Result {
        self.try_text(out).map_err(|_| fmt::Error)
    }

    pub fn try_text(&self, out: &mut impl Write) -> Result<(), DebugError> {
        self.try_text_metered(out, &mut 0)
    }

    pub fn try_text_metered(
        &self,
        out: &mut impl Write,
        units: &mut usize,
    ) -> Result<(), DebugError> {
        match &self.0 {
            Repr::String(s) => out.write_str(s)?,
            Repr::OwnedString(s, _) => out.write_str(s)?,
            Repr::Bytes(bytes) => write!(out, "<Bytes {}>", bytes.len())?,
            Repr::Json(_) => write_json(self, out, units).map_err(|error| match error {
                EncodeJsonError::Heap => DebugError::Heap,
                _ => DebugError::Sink,
            })?,
            Repr::Struct(_) if self.is_error() => out.write_str(
                self.error_message()
                    .and_then(Value::as_str)
                    .ok_or(DebugError::Sink)?,
            )?,
            _ => return self.try_debug_metered(out, units),
        }
        Ok(())
    }

    /// The debug form (2.4). A String is quoted with the escapes of 2.3.
    pub fn write_debug(&self, out: &mut impl Write) -> fmt::Result {
        self.try_debug(out).map_err(|_| fmt::Error)
    }

    /// `write_debug` that tells the heap from the sink: a failure of the
    /// walk's own memory is `DebugError::Heap`.
    pub fn try_debug(&self, out: &mut impl Write) -> Result<(), DebugError> {
        self.try_debug_metered(out, &mut 0)
    }

    pub fn try_debug_metered(
        &self,
        out: &mut impl Write,
        units: &mut usize,
    ) -> Result<(), DebugError> {
        match &self.0 {
            Repr::List(_)
            | Repr::Map(_)
            | Repr::Set(_)
            | Repr::Struct(_)
            | Repr::Enum(_)
            | Repr::Result(_) => walk::write_compound(self, out, units),
            _ => Ok(self.write_scalar(out)?),
        }
    }

    /// The debug form of a value that holds no other value.
    pub(crate) fn write_scalar(&self, out: &mut impl Write) -> fmt::Result {
        match &self.0 {
            Repr::UInt64(n) => write!(out, "{n}"),
            Repr::Float32(x) => write_float(out, f64::from(*x)),
            Repr::Int(n) => write!(out, "{n}"),
            Repr::Float(x) => write_float(out, *x),
            Repr::Bool(b) => write!(out, "{b}"),
            Repr::Nil => out.write_str("nil"),
            Repr::Void => Err(fmt::Error),
            Repr::String(s) => write_quoted(out, s),
            Repr::OwnedString(s, _) => write_quoted(out, s),
            Repr::Bytes(bytes) => {
                const PREVIEW: usize = 32;
                write!(out, "<Bytes {}", bytes.len())?;
                if !bytes.is_empty() {
                    out.write_char(' ')?;
                    for byte in bytes.iter().take(PREVIEW) {
                        write!(out, "{byte:02x}")?;
                    }
                    if bytes.len() > PREVIEW {
                        out.write_str("...")?;
                    }
                }
                out.write_char('>')
            }
            Repr::List(_)
            | Repr::Map(_)
            | Repr::Set(_)
            | Repr::Struct(_)
            | Repr::Enum(_)
            | Repr::Result(_) => Err(fmt::Error),
            Repr::Range {
                start,
                end,
                exclusive,
            } => write!(out, "{start}{}{end}", if *exclusive { "..." } else { ".." }),
            Repr::Fn(_) => out.write_str("<Fn>"),
            Repr::Task(_) | Repr::TaskRef(_) => out.write_str("<Task>"),
            Repr::Channel(_) => out.write_str("<Channel>"),
            Repr::Resource(token) => write!(out, "<{}>", token.name()),
            Repr::Json(_) => out.write_str("<JSON.Value>"),
        }
    }

    /// `Value.equal` (`vm/equal.c`): two values of one kind are equal when
    /// their contents are, a list item by item on a work stack. Values of
    /// different kinds are not equal, and a Void equals a Void. `None` only
    /// when the work stack cannot grow.
    pub fn deep_equal(&self, other: &Value) -> Option<bool> {
        self.deep_equal_metered(other, &mut 0)
    }

    pub fn deep_equal_metered(&self, other: &Self, units: &mut usize) -> Option<bool> {
        walk::deep_equal(self, other, units)
    }
}

#[cfg(feature = "profile")]
impl Clone for Value {
    fn clone(&self) -> Self {
        crate::profile::cloned();
        Self(self.0.clone())
    }
}

impl Drop for Value {
    #[inline]
    fn drop(&mut self) {
        #[cfg(feature = "profile")]
        crate::profile::dropped();
        if holders(&self.0) == 1 {
            drop_pending(self);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slice_probe_matches_the_rc_header_and_payload_layout() {
        use core::alloc::Layout;

        for len in [0, 1, 32] {
            let values: [Value; 32] = core::array::from_fn(|_| Value::nil());
            let slice = values.get(..len).unwrap();
            let (bytes, wide) = slice_probe_layout::<Value>(len);
            let actual = if wide {
                Layout::array::<AlignedWord>(bytes.div_ceil(size_of::<AlignedWord>())).unwrap()
            } else {
                Layout::array::<usize>(bytes.div_ceil(size_of::<usize>())).unwrap()
            };
            let (expected, _) = Layout::new::<[usize; 2]>()
                .extend(Layout::for_value(slice))
                .unwrap();
            assert_eq!(actual, expected.pad_to_align());
            let (rc_bytes, held) = micro_testkit::Counting::peak_of(|| Rc::<[Value]>::from(slice));
            assert_eq!(actual.size(), rc_bytes);
            drop(held);
        }
    }
}
