use alloc::collections::TryReserveError;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::{self, Write};

use crate::drop::DropNode;
use crate::value::{Repr, try_rc};
use crate::{BuildError, List, Map, Value};

pub enum JsonNode {
    Null,
    Bool(bool),
    Int(i64),
    BigInt(String),
    Float { value: f64, rounded: f32 },
    String(String),
    Array(Vec<Value>),
    Object(Map),
}

impl fmt::Debug for JsonNode {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("<JSON.Value>")
    }
}

impl JsonNode {
    pub(crate) fn drain_values(&mut self, visit: &mut impl FnMut(&mut Value)) {
        match self {
            Self::Array(items) => items.iter_mut().for_each(visit),
            Self::Object(members) => members.drain_values(visit),
            _ => {}
        }
    }

    pub(crate) fn scalar_equal(&self, other: &Self, units: &mut usize) -> bool {
        use JsonNode::{BigInt, Bool, Float, Int, Null, String};

        match (self, other) {
            (Null, Null) => true,
            (Bool(a), Bool(b)) => a == b,
            (String(a), String(b)) | (BigInt(a), BigInt(b)) => {
                if a.len() == b.len() && !core::ptr::eq(a, b) {
                    *units = units.saturating_add(a.len() / 64);
                }
                a == b
            }
            (Int(a), Int(b)) => a == b,
            (Float { value: a, .. }, Float { value: b, .. }) => a == b,
            (Int(int), BigInt(big)) | (BigInt(big), Int(int)) => big.parse::<i64>() == Ok(*int),
            (Int(int), Float { value, .. }) | (Float { value, .. }, Int(int)) => {
                int_float_equal(*int, *value)
            }
            (BigInt(big), Float { value, .. }) | (Float { value, .. }, BigInt(big)) => {
                big_float_equal(big, *value, units)
            }
            _ => false,
        }
    }

    pub(crate) fn into_value(self) -> Result<Value, TryReserveError> {
        Ok(Value(Repr::Json(try_rc(DropNode::new(self))?)))
    }

    pub fn variant_index(&self) -> usize {
        match self {
            Self::Null => 0,
            Self::Bool(_) => 1,
            Self::Int(_) => 2,
            Self::BigInt(_) => 3,
            Self::Float { .. } => 4,
            Self::String(_) => 5,
            Self::Array(_) => 6,
            Self::Object(_) => 7,
        }
    }

    pub fn try_value(&self) -> Result<Value, TryReserveError> {
        match self {
            Self::Null => Ok(Value::nil()),
            Self::Bool(value) => Ok(Value::bool(*value)),
            Self::Int(value) => Ok(Value::int(*value)),
            Self::Float { value, .. } => Ok(Value::float(*value)),
            Self::String(text) | Self::BigInt(text) => Value::try_string(text),
            Self::Array(items) => {
                Value::try_list(List::try_build(items.len(), items.iter().cloned())?)
            }
            Self::Object(members) => Value::try_map(members.clone()),
        }
    }
}

const INT_LIMIT: f64 = 9_223_372_036_854_775_808.0;

#[allow(
    clippy::cast_possible_truncation,
    reason = "check the range and integrality before casting"
)]
fn int_float_equal(int: i64, float: f64) -> bool {
    (-INT_LIMIT..INT_LIMIT).contains(&float) && float % 1.0 == 0.0 && float as i64 == int
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a finite Float of magnitude at least 2^63 has a decimal exponent in 18..=308"
)]
fn big_float_equal(big: &str, float: f64, units: &mut usize) -> bool {
    if float.abs() < INT_LIMIT || float % 1.0 != 0.0 {
        return false;
    }
    let exponent = u32::try_from((float.to_bits() >> 52) & 0x7ff)
        .unwrap_or(0)
        .saturating_sub(1022);
    let digits = big.strip_prefix('-').unwrap_or(big).len();
    let min = (f64::from(exponent.saturating_sub(1)) * core::f64::consts::LOG10_2) as usize;
    let max = (f64::from(exponent) * core::f64::consts::LOG10_2) as usize;
    if !(min.saturating_add(1)..=max.saturating_add(1)).contains(&digits) {
        return false;
    }
    let shifts = usize::try_from(exponent.saturating_sub(53) / 32).unwrap_or(usize::MAX);
    *units = units.saturating_add(shifts.saturating_add(1));
    let mut remaining = DecimalMatch(big);
    write!(remaining, "{float:.0}").is_ok() && remaining.0.is_empty()
}

struct DecimalMatch<'a>(&'a str);

impl Write for DecimalMatch<'_> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.0 = self.0.strip_prefix(text).ok_or(fmt::Error)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ParseJsonError {
    Empty,
    Invalid,
    Trailing,
    Control,
    NonFinite,
    Heap,
}

impl From<TryReserveError> for ParseJsonError {
    fn from(_: TryReserveError) -> Self {
        Self::Heap
    }
}

impl From<BuildError> for ParseJsonError {
    fn from(error: BuildError) -> Self {
        match error {
            BuildError::BadKey => Self::Invalid,
            BuildError::Heap => Self::Heap,
        }
    }
}

use ParseJsonError::{Control, Empty, Heap, Invalid, NonFinite, Trailing};

impl Value {
    pub fn parse_json(text: &str) -> Result<Self, ParseJsonError> {
        let parsed = Parser {
            rest: text,
            non_finite: false,
        }
        .parse();
        match parsed {
            Err(error) if error != Heap && control_in_string(text) => Err(Control),
            other => other,
        }
    }

    pub fn as_json(&self) -> Option<&JsonNode> {
        match &self.0 {
            Repr::Json(node) => Some(node),
            _ => None,
        }
    }
}

enum Frame {
    Array(Vec<Value>),
    Object(Map, Value),
}

impl Frame {
    fn close(&self) -> char {
        match self {
            Self::Array(_) => ']',
            Self::Object(..) => '}',
        }
    }

    #[allow(
        clippy::disallowed_methods,
        reason = "reserve before growing the array"
    )]
    fn add(&mut self, value: Value) -> Result<(), ParseJsonError> {
        match self {
            Self::Array(items) => {
                items.try_reserve(1)?;
                items.push(value);
            }
            Self::Object(members, key) => {
                *members = members.try_put(core::mem::replace(key, Value::nil()), value)?;
            }
        }
        Ok(())
    }

    fn finish(self) -> JsonNode {
        match self {
            Self::Array(items) => JsonNode::Array(items),
            Self::Object(members, _) => JsonNode::Object(members),
        }
    }
}

struct Parser<'a> {
    rest: &'a str,
    non_finite: bool,
}

impl<'a> Parser<'a> {
    #[allow(
        clippy::disallowed_methods,
        reason = "reserve before growing the stack"
    )]
    fn parse(mut self) -> Result<Value, ParseJsonError> {
        self.space();
        if self.rest.is_empty() {
            return Err(Empty);
        }
        let mut stack: Vec<Frame> = Vec::new();
        loop {
            self.space();
            let frame = if self.eat('[') {
                Some(Frame::Array(Vec::new()))
            } else if self.eat('{') {
                Some(Frame::Object(Map::new(), Value::nil()))
            } else {
                None
            };
            let mut value = if let Some(mut frame) = frame {
                self.space();
                if self.eat(frame.close()) {
                    frame.finish().into_value()?
                } else {
                    self.prepare(&mut frame)?;
                    stack.try_reserve(1)?;
                    stack.push(frame);
                    continue;
                }
            } else {
                self.leaf(stack.is_empty())?.into_value()?
            };

            loop {
                self.space();
                let Some(frame) = stack.last_mut() else {
                    if !self.rest.is_empty() {
                        return Err(Trailing);
                    }
                    return if self.non_finite {
                        Err(NonFinite)
                    } else {
                        Ok(value)
                    };
                };
                frame.add(value)?;
                if self.eat(',') {
                    self.prepare(frame)?;
                    break;
                }
                if !self.eat(frame.close()) {
                    return Err(Invalid);
                }
                value = stack.pop().ok_or(Invalid)?.finish().into_value()?;
            }
        }
    }

    fn prepare(&mut self, frame: &mut Frame) -> Result<(), ParseJsonError> {
        if let Frame::Object(_, key) = frame {
            self.space();
            *key = Value::try_owned_string(self.string()?)?;
            self.space();
            if !self.eat(':') {
                return Err(Invalid);
            }
        }
        Ok(())
    }

    fn leaf(&mut self, root: bool) -> Result<JsonNode, ParseJsonError> {
        match self.peek() {
            Some(b'"') => Ok(JsonNode::String(self.string()?)),
            Some(b'-' | b'0'..=b'9') => self.number(),
            Some(b't') => self.keyword("true", JsonNode::Bool(true), root),
            Some(b'f') => self.keyword("false", JsonNode::Bool(false), root),
            Some(b'n') => self.keyword("null", JsonNode::Null, root),
            _ => Err(Invalid),
        }
    }

    fn keyword(
        &mut self,
        text: &str,
        node: JsonNode,
        root: bool,
    ) -> Result<JsonNode, ParseJsonError> {
        self.rest = self.rest.strip_prefix(text).ok_or(Invalid)?;
        if root
            && self
                .peek()
                .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            return Err(Invalid);
        }
        Ok(node)
    }

    fn number(&mut self) -> Result<JsonNode, ParseJsonError> {
        let start = self.rest;
        self.eat('-');
        if !self.eat('0') {
            self.digits()?;
        }
        let fraction = self.eat('.');
        if fraction {
            self.digits()?;
        }
        let exponent = self.eat('e') || self.eat('E');
        if exponent {
            if !self.eat('+') {
                self.eat('-');
            }
            self.digits()?;
        }
        let text = start
            .get(..start.len().saturating_sub(self.rest.len()))
            .ok_or(Invalid)?;
        if fraction || exponent {
            let value: f64 = text.parse().map_err(|_| Invalid)?;
            if !value.is_finite() {
                self.non_finite = true;
                return Ok(JsonNode::Null);
            }
            let rounded = text.parse().map_err(|_| Invalid)?;
            Ok(JsonNode::Float { value, rounded })
        } else if let Ok(value) = text.parse() {
            Ok(JsonNode::Int(value))
        } else {
            let mut owned = String::new();
            append(&mut owned, text)?;
            Ok(JsonNode::BigInt(owned))
        }
    }

    fn digits(&mut self) -> Result<(), ParseJsonError> {
        let rest = self.rest.trim_start_matches(|c: char| c.is_ascii_digit());
        if rest.len() == self.rest.len() {
            return Err(Invalid);
        }
        self.rest = rest;
        Ok(())
    }

    fn string(&mut self) -> Result<String, ParseJsonError> {
        if !self.eat('"') {
            return Err(Invalid);
        }
        let mut text = String::new();
        loop {
            let index = self
                .rest
                .bytes()
                .position(|b| b == b'"' || b == b'\\' || b < 0x20)
                .ok_or(Invalid)?;
            let (run, rest) = self.rest.split_at_checked(index).ok_or(Invalid)?;
            self.rest = rest;
            append(&mut text, run)?;
            if self.eat('"') {
                return Ok(text);
            }
            if !self.eat('\\') {
                return Err(Invalid);
            }
            let escaped = self.escape()?;
            let mut utf8 = [0; 4];
            append(&mut text, escaped.encode_utf8(&mut utf8))?;
        }
    }

    fn escape(&mut self) -> Result<char, ParseJsonError> {
        let escape = self.peek().ok_or(Invalid)?;
        self.rest = self.rest.get(1..).ok_or(Invalid)?;
        Ok(match escape {
            b'"' => '"',
            b'\\' => '\\',
            b'/' => '/',
            b'b' => '\u{8}',
            b'f' => '\u{c}',
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            b'u' => return self.unicode(),
            _ => return Err(Invalid),
        })
    }

    fn unicode(&mut self) -> Result<char, ParseJsonError> {
        let high = self.hex_quad()?;
        let code = if (0xd800..=0xdbff).contains(&high) {
            self.rest = self.rest.strip_prefix("\\u").ok_or(Invalid)?;
            let low = self.hex_quad()?;
            if !(0xdc00..=0xdfff).contains(&low) {
                return Err(Invalid);
            }
            0x10000u32.saturating_add((u32::from(high & 0x3ff) << 10) | u32::from(low & 0x3ff))
        } else {
            u32::from(high)
        };
        char::from_u32(code).ok_or(Invalid)
    }

    fn hex_quad(&mut self) -> Result<u16, ParseJsonError> {
        let (digits, rest) = self.rest.split_at_checked(4).ok_or(Invalid)?;
        if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Invalid);
        }
        let value = u16::from_str_radix(digits, 16).map_err(|_| Invalid)?;
        self.rest = rest;
        Ok(value)
    }

    fn space(&mut self) {
        self.rest = self.rest.trim_start_matches([' ', '\t', '\r', '\n']);
    }

    fn peek(&self) -> Option<u8> {
        self.rest.as_bytes().first().copied()
    }

    fn eat(&mut self, c: char) -> bool {
        if let Some(rest) = self.rest.strip_prefix(c) {
            self.rest = rest;
            true
        } else {
            false
        }
    }
}

fn append(text: &mut String, run: &str) -> Result<(), TryReserveError> {
    text.try_reserve(run.len())?;
    text.push_str(run);
    Ok(())
}

fn control_in_string(text: &str) -> bool {
    let mut quoted = false;
    let mut escaped = false;
    for byte in text.bytes() {
        if quoted && byte < 0x20 {
            return true;
        }
        if escaped {
            escaped = false;
        } else if quoted && byte == b'\\' {
            escaped = true;
        } else if byte == b'"' {
            quoted = !quoted;
        }
    }
    false
}
