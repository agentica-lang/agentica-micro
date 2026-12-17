use alloc::collections::TryReserveError;
use alloc::string::String;
use alloc::vec::{IntoIter, Vec};
use core::fmt::{self, Write};
use core::iter::Zip;
use core::slice;

use crate::float_text::write_float;
use crate::json::JsonNode;
use crate::value::Repr;
use crate::{Entry, Iter, Value};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EncodeJsonError {
    Heap,
    NonFinite,
    Invalid,
    Sink,
}

use EncodeJsonError::{Heap, Invalid, NonFinite, Sink};

impl From<TryReserveError> for EncodeJsonError {
    fn from(_: TryReserveError) -> Self {
        Heap
    }
}

impl From<fmt::Error> for EncodeJsonError {
    fn from(_: fmt::Error) -> Self {
        Sink
    }
}

struct Buffer(String);

impl Write for Buffer {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.0.try_reserve(text.len()).map_err(|_| fmt::Error)?;
        self.0.push_str(text);
        Ok(())
    }
}

impl Value {
    pub fn encode_json(&self) -> Result<Value, EncodeJsonError> {
        self.encode_json_metered(&mut 0)
    }

    pub fn encode_json_metered(&self, units: &mut usize) -> Result<Value, EncodeJsonError> {
        let mut out = Buffer(String::new());
        write_json(self, &mut out, units)
            .map_err(|error| if error == Sink { Heap } else { error })?;
        Ok(Value::try_owned_string(out.0)?)
    }
}

pub(crate) enum Children<'a> {
    List(Iter<'a>),
    Slice(slice::Iter<'a, Value>),
    Map(IntoIter<&'a Entry>, bool),
    Fields(Zip<slice::Iter<'a, String>, slice::Iter<'a, Value>>),
}

pub(crate) struct Child<'a> {
    pub(crate) key: Option<&'a str>,
    pub(crate) value: Option<&'a Value>,
}

impl<'a> Child<'a> {
    fn item(value: &'a Value) -> Self {
        Self {
            key: None,
            value: Some(value),
        }
    }
}

impl<'a> Children<'a> {
    pub(crate) fn next(&mut self, units: &mut usize) -> Result<Option<Child<'a>>, EncodeJsonError> {
        match self {
            Self::List(items) => Ok(items.next().map(Child::item)),
            Self::Slice(items) => Ok(items.next().map(Child::item)),
            Self::Map(entries, native) => entries
                .next()
                .map(|entry| {
                    if *native {
                        *units = units.saturating_add(entry.key().byte_units());
                    }
                    Ok(Child {
                        key: Some(entry.key().as_str().ok_or(Invalid)?),
                        value: Some(entry.value()),
                    })
                })
                .transpose(),
            Self::Fields(fields) => {
                for (key, value) in fields {
                    let child = match &value.0 {
                        Repr::Enum(e) if e.ty.owner() == "JSON.Field" => match e.ty.name() {
                            "Absent" => continue,
                            "Null" => None,
                            "Value" => Some(e.payload.first().ok_or(Invalid)?),
                            _ => return Err(Invalid),
                        },
                        _ => Some(value),
                    };
                    return Ok(Some(Child {
                        key: Some(key),
                        value: child,
                    }));
                }
                Ok(None)
            }
        }
    }
}

struct Frame<'a> {
    children: Children<'a>,
    close: &'static str,
    first: bool,
}

impl<'a> Frame<'a> {
    fn new(children: Children<'a>, close: &'static str) -> Self {
        Self {
            children,
            close,
            first: true,
        }
    }
}

#[allow(
    clippy::disallowed_methods,
    reason = "reserve before growing the work stack"
)]
pub(crate) fn write_json(
    root: &Value,
    out: &mut impl Write,
    units: &mut usize,
) -> Result<(), EncodeJsonError> {
    let mut stack: Vec<Frame<'_>> = Vec::new();
    let mut value = Some(root);
    loop {
        if let Some(frame) = item(value, out)? {
            stack.try_reserve(1)?;
            stack.push(frame);
        }
        loop {
            let Some(top) = stack.last_mut() else {
                return Ok(());
            };
            if let Some(child) = top.children.next(units)? {
                if !top.first {
                    out.write_char(',')?;
                }
                top.first = false;
                if let Some(key) = child.key {
                    quoted(out, key)?;
                    out.write_char(':')?;
                }
                value = child.value;
                break;
            }
            out.write_str(top.close)?;
            stack.pop();
        }
    }
}

pub(crate) fn unwrap_optional(mut value: Option<&Value>) -> Option<&Value> {
    while let Some(Repr::Enum(e)) = value.map(|item| &item.0) {
        if !e.ty.is_optional() {
            break;
        }
        value = e.payload.first();
    }
    value
}

fn item<'a>(
    value: Option<&'a Value>,
    out: &mut impl Write,
) -> Result<Option<Frame<'a>>, EncodeJsonError> {
    let Some(value) = unwrap_optional(value) else {
        out.write_str("null")?;
        return Ok(None);
    };
    if let Some(text) = value.as_str() {
        quoted(out, text)?;
        return Ok(None);
    }

    match &value.0 {
        Repr::Nil => out.write_str("null")?,
        Repr::Bool(flag) => boolean(out, *flag)?,
        Repr::Int(number) => write!(out, "{number}")?,
        Repr::UInt64(number) => write!(out, "{number}")?,
        Repr::Float(number) => float(out, *number)?,
        Repr::List(list) => {
            out.write_char('[')?;
            return Ok(Some(Frame::new(Children::List(list.iter()), "]")));
        }
        Repr::Map(map) => {
            out.write_char('{')?;
            return Ok(Some(Frame::new(
                Children::Map(map.entries()?.into_iter(), true),
                "}",
            )));
        }
        Repr::Struct(s) => {
            out.write_char('{')?;
            let fields = s.ty.fields().iter().zip(s.fields.iter());
            return Ok(Some(Frame::new(Children::Fields(fields), "}")));
        }
        Repr::Enum(e) if e.ty.is_nullary_enum() => quoted(out, e.ty.name())?,
        Repr::Enum(e) => {
            out.write_str("{\"tag\":")?;
            quoted(out, e.ty.name())?;
            out.write_str(",\"values\":[")?;
            return Ok(Some(Frame::new(Children::Slice(e.payload.iter()), "]}")));
        }
        Repr::Json(node) => return json_item(node, out),
        _ => return Err(Invalid),
    };
    Ok(None)
}

fn json_item<'a>(
    node: &'a JsonNode,
    out: &mut impl Write,
) -> Result<Option<Frame<'a>>, EncodeJsonError> {
    match node {
        JsonNode::Null => out.write_str("null")?,
        JsonNode::Bool(flag) => boolean(out, *flag)?,
        JsonNode::Int(number) => write!(out, "{number}")?,
        JsonNode::BigInt(text) => out.write_str(text)?,
        JsonNode::Float { value, .. } => float(out, *value)?,
        JsonNode::String(text) => quoted(out, text)?,
        JsonNode::Array(items) => {
            out.write_char('[')?;
            return Ok(Some(Frame::new(Children::Slice(items.iter()), "]")));
        }
        JsonNode::Object(map) => {
            out.write_char('{')?;
            return Ok(Some(Frame::new(
                Children::Map(map.entries()?.into_iter(), false),
                "}",
            )));
        }
    }
    Ok(None)
}

fn boolean(out: &mut impl Write, flag: bool) -> fmt::Result {
    out.write_str(if flag { "true" } else { "false" })
}

fn float(out: &mut impl Write, value: f64) -> Result<(), EncodeJsonError> {
    if !value.is_finite() {
        return Err(NonFinite);
    }
    Ok(write_float(out, value)?)
}

fn quoted(out: &mut impl Write, text: &str) -> fmt::Result {
    out.write_char('"')?;
    let mut rest = text;
    while let Some(pos) = rest
        .bytes()
        .position(|b| b < 0x20 || matches!(b, b'"' | b'\\' | 0x7f))
    {
        let (run, next) = rest.split_at_checked(pos).ok_or(fmt::Error)?;
        out.write_str(run)?;
        let byte = *next.as_bytes().first().ok_or(fmt::Error)?;
        match byte {
            b'"' => out.write_str("\\\"")?,
            b'\\' => out.write_str("\\\\")?,
            8 => out.write_str("\\b")?,
            9 => out.write_str("\\t")?,
            10 => out.write_str("\\n")?,
            12 => out.write_str("\\f")?,
            13 => out.write_str("\\r")?,
            other => write!(out, "\\u{other:04x}")?,
        }
        rest = next.get(1..).ok_or(fmt::Error)?;
    }
    out.write_str(rest)?;
    out.write_char('"')
}
