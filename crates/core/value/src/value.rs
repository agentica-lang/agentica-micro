use alloc::rc::Rc;
use core::fmt::{self, Write};
use core::mem;

use crate::drop::drop_list;
use crate::float_text::write_float;
use crate::list::List;
use crate::walk;

#[derive(Debug, Clone)]
pub(crate) enum Repr {
    Int(i64),
    Float(f64),
    Bool(bool),
    Nil,
    Void,
    String(Rc<str>),
    List(Rc<List>),
}

/// A value of the language. Immutable, and shared by counting: a clone of a
/// String is a count.
#[derive(Debug, Clone)]
pub struct Value(pub(crate) Repr);

impl Value {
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

    pub fn string(s: impl Into<Rc<str>>) -> Self {
        Self(Repr::String(s.into()))
    }

    pub fn list(list: List) -> Self {
        Self(Repr::List(Rc::new(list)))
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
    /// `-0.0`), Bool, Nil (always equal) and String (same bytes) of one kind.
    /// `None` for any other pair, which the interpreter makes an internal
    /// error. A list is one of them: `==` on lists is `Value.equal`.
    pub fn equal(&self, other: &Value) -> Option<bool> {
        match (&self.0, &other.0) {
            (Repr::Int(x), Repr::Int(y)) => Some(x == y),
            (Repr::Float(x), Repr::Float(y)) => Some(x == y),
            (Repr::Bool(x), Repr::Bool(y)) => Some(x == y),
            (Repr::Nil, Repr::Nil) => Some(true),
            (Repr::String(x), Repr::String(y)) => Some(x == y),
            _ => None,
        }
    }

    /// `SAME` (18.4.3): false when the kinds differ; a Float is the same as
    /// another by `eqv?` (NaN is the same as NaN, `0.0` is not the same as
    /// `-0.0`); other pairs as `equal`.
    pub fn same(&self, other: &Value) -> Option<bool> {
        match (&self.0, &other.0) {
            (Repr::Float(x), Repr::Float(y)) => Some(if x.is_nan() {
                y.is_nan()
            } else {
                x == y && x.is_sign_negative() == y.is_sign_negative()
            }),
            (x, y) if core::mem::discriminant(x) != core::mem::discriminant(y) => Some(false),
            _ => self.equal(other),
        }
    }

    /// The text form (2.4): a String as it is, anything else in debug form.
    /// `Err` when the sink fails, and for a Void, which has no text form (the
    /// checker rejects one).
    pub fn write_text(&self, out: &mut impl Write) -> fmt::Result {
        match &self.0 {
            Repr::String(s) => out.write_str(s),
            _ => self.write_debug(out),
        }
    }

    /// The debug form (2.4). A String is quoted with the escapes of 2.3; a
    /// character outside ASCII prints raw (the table of those that need an
    /// escape comes with the first golden that has one).
    pub fn write_debug(&self, out: &mut impl Write) -> fmt::Result {
        match &self.0 {
            Repr::List(list) => walk::write_list(list, out),
            _ => self.write_scalar(out),
        }
    }

    /// The debug form of a value that holds no other value.
    pub(crate) fn write_scalar(&self, out: &mut impl Write) -> fmt::Result {
        match &self.0 {
            Repr::Int(n) => write!(out, "{n}"),
            Repr::Float(x) => write_float(out, *x),
            Repr::Bool(b) => write!(out, "{b}"),
            Repr::Nil => out.write_str("nil"),
            Repr::Void => Err(fmt::Error),
            Repr::String(s) => write_quoted(out, s),
            Repr::List(_) => Err(fmt::Error),
        }
    }

    /// `Value.equal` (`vm/equal.c`): two values of one kind are equal when
    /// their contents are, a list item by item on a work stack. Values of
    /// different kinds are not equal, and a Void equals a Void. `None` only
    /// when the work stack cannot grow.
    pub fn deep_equal(&self, other: &Value) -> Option<bool> {
        walk::deep_equal(self, other)
    }
}

impl Drop for Value {
    fn drop(&mut self) {
        match &self.0 {
            Repr::List(list) if Rc::strong_count(list) == 1 => {
                if let Repr::List(list) = mem::replace(&mut self.0, Repr::Nil) {
                    drop_list(list);
                }
            }
            Repr::List(_)
            | Repr::Int(_)
            | Repr::Float(_)
            | Repr::Bool(_)
            | Repr::Nil
            | Repr::Void
            | Repr::String(_) => {}
        }
    }
}

fn write_quoted(out: &mut impl Write, s: &str) -> fmt::Result {
    out.write_char('"')?;
    for c in s.chars() {
        match c {
            '"' => out.write_str("\\\"")?,
            '\\' => out.write_str("\\\\")?,
            '\x07' => out.write_str("\\a")?,
            '\x08' => out.write_str("\\b")?,
            '\t' => out.write_str("\\t")?,
            '\n' => out.write_str("\\n")?,
            '\x0b' => out.write_str("\\v")?,
            '\x0c' => out.write_str("\\f")?,
            '\r' => out.write_str("\\r")?,
            '\x1b' => out.write_str("\\e")?,
            c if c.is_ascii_control() => write!(out, "\\u{:04X}", u32::from(c))?,
            c => out.write_char(c)?,
        }
    }
    out.write_char('"')
}
