use alloc::string::String;
use alloc::vec::Vec;

use crate::json::JsonNode;
use crate::json_encode::{Children, EncodeJsonError, unwrap_optional};
use crate::value::Repr;
use crate::{Map, Value};

use EncodeJsonError::{Heap, Invalid, NonFinite};

enum Output<'a> {
    Array(Vec<Value>),
    Object(Map),
    Tagged(&'a str, Vec<Value>),
}

struct Frame<'a> {
    children: Children<'a>,
    output: Output<'a>,
    key: Option<&'a str>,
}

impl<'a> Frame<'a> {
    fn new(children: Children<'a>, output: Output<'a>) -> Self {
        Self {
            children,
            output,
            key: None,
        }
    }

    #[allow(
        clippy::disallowed_methods,
        reason = "reserve before growing the array"
    )]
    fn add(&mut self, value: Value) -> Result<(), EncodeJsonError> {
        match &mut self.output {
            Output::Array(items) | Output::Tagged(_, items) => {
                items.try_reserve(1)?;
                items.push(value);
            }
            Output::Object(members) => {
                let key = Value::try_string(self.key.ok_or(Invalid)?)?;
                *members = put(members, key, value)?;
            }
        }
        Ok(())
    }

    fn finish(self) -> Result<Value, EncodeJsonError> {
        let node = match self.output {
            Output::Array(items) => JsonNode::Array(items),
            Output::Object(members) => JsonNode::Object(members),
            Output::Tagged(name, items) => {
                let tag = string(name)?.into_value()?;
                let list = JsonNode::Array(items).into_value()?;
                let members = put(&Map::new(), Value::try_string("tag")?, tag)?;
                JsonNode::Object(put(&members, Value::try_string("values")?, list)?)
            }
        };
        Ok(node.into_value()?)
    }
}

fn put(map: &Map, key: Value, value: Value) -> Result<Map, EncodeJsonError> {
    map.try_put(key, value).map_err(|error| match error {
        crate::BuildError::Heap => Heap,
        crate::BuildError::BadKey => Invalid,
    })
}

fn string(text: &str) -> Result<JsonNode, EncodeJsonError> {
    let mut owned = String::new();
    owned.try_reserve_exact(text.len())?;
    owned.push_str(text);
    Ok(JsonNode::String(owned))
}

enum Item<'a> {
    Value(Value),
    Frame(Frame<'a>),
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "Float32 uses ordinary IEEE rounding for an existing Float"
)]
fn item(input: Option<&Value>) -> Result<Item<'_>, EncodeJsonError> {
    let Some(value) = unwrap_optional(input) else {
        return Ok(Item::Value(JsonNode::Null.into_value()?));
    };
    if let Some(text) = value.as_str() {
        return Ok(Item::Value(string(text)?.into_value()?));
    }
    let node = match &value.0 {
        Repr::Json(_) => return Ok(Item::Value(value.clone())),
        Repr::Nil => JsonNode::Null,
        Repr::Bool(flag) => JsonNode::Bool(*flag),
        Repr::Int(number) => JsonNode::Int(*number),
        Repr::UInt64(number) => match i64::try_from(*number) {
            Ok(n) => JsonNode::Int(n),
            Err(_) => {
                let mut text = alloc::string::String::new();
                text.try_reserve(20)?;
                let _ = core::fmt::write(&mut text, format_args!("{number}"));
                JsonNode::BigInt(text)
            }
        },
        Repr::Float(number) if number.is_finite() => JsonNode::Float {
            value: *number,
            rounded: *number as f32,
        },
        Repr::Float(_) => return Err(NonFinite),
        Repr::List(list) => {
            return Ok(Item::Frame(Frame::new(
                Children::List(list.iter()),
                Output::Array(Vec::new()),
            )));
        }
        Repr::Map(map) => {
            return Ok(Item::Frame(Frame::new(
                Children::Map(map.entries()?.into_iter(), true),
                Output::Object(Map::new()),
            )));
        }
        Repr::Struct(s) => {
            return Ok(Item::Frame(Frame::new(
                Children::Fields(s.ty.fields().iter().zip(s.fields.iter())),
                Output::Object(Map::new()),
            )));
        }
        Repr::Enum(e) if e.ty.is_nullary_enum() => string(e.ty.name())?,
        Repr::Enum(e) => {
            return Ok(Item::Frame(Frame::new(
                Children::Slice(e.payload.iter()),
                Output::Tagged(e.ty.name(), Vec::new()),
            )));
        }
        _ => return Err(Invalid),
    };
    Ok(Item::Value(node.into_value()?))
}

impl Value {
    pub fn json_from(&self) -> Result<Self, EncodeJsonError> {
        self.json_from_metered(&mut 0)
    }

    #[allow(
        clippy::disallowed_methods,
        reason = "reserve before growing the work stack"
    )]
    pub fn json_from_metered(&self, cost: &mut usize) -> Result<Self, EncodeJsonError> {
        let mut stack: Vec<Frame<'_>> = Vec::new();
        let mut input = Some(self);
        loop {
            *cost = cost.saturating_add(1);
            let mut value = match item(input)? {
                Item::Value(value) => value,
                Item::Frame(mut frame) => {
                    if matches!(frame.output, Output::Tagged(..)) {
                        *cost = cost.saturating_add(2);
                    }
                    if let Some(child) = frame.children.next(cost)? {
                        input = child.value;
                        frame.key = child.key;
                        stack.try_reserve(1)?;
                        stack.push(frame);
                        continue;
                    }
                    frame.finish()?
                }
            };
            loop {
                let Some(frame) = stack.last_mut() else {
                    return Ok(value);
                };
                frame.add(value)?;
                if let Some(child) = frame.children.next(cost)? {
                    input = child.value;
                    frame.key = child.key;
                    break;
                }
                value = stack.pop().ok_or(Invalid)?.finish()?;
            }
        }
    }
}
