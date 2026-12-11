use alloc::string::String;
use core::fmt::{self, Write};

use micro_diag::Code;
use micro_value::{EncodeJsonError, JsonNode, ParseJsonError, Value, write_quoted};

use crate::{HEAP, Outcome, WRONG};

pub(crate) fn parse(args: &[Value]) -> Outcome {
    let [arg] = args else {
        return WRONG;
    };
    let Some(text) = arg.as_str() else {
        return WRONG;
    };
    let message = match Value::parse_json(text) {
        Ok(node) => return success(node),
        Err(ParseJsonError::Heap) => return HEAP,
        Err(ParseJsonError::Empty) => "JSON.parse: expected a JSON value",
        Err(ParseJsonError::Invalid) => "JSON.parse: invalid JSON",
        Err(ParseJsonError::Trailing) => "JSON.parse: unexpected content after the JSON value",
        Err(ParseJsonError::Control) => "JSON.parse: unescaped control character in a JSON string",
        Err(ParseJsonError::NonFinite) => "JSON.parse: JSON number is not finite",
    };
    Value::try_string(message).map_or(HEAP, |message| Outcome::ErrorResult("json.parse", message))
}

pub(crate) fn encode(args: &[Value], units: &mut usize) -> Outcome {
    let [value] = args else {
        return WRONG;
    };
    built(value.encode_json_metered(units))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Json {
    From,
    Null,
    IsNull,
    Get,
    At,
    String,
    Int,
    Float,
    Bool,
    List,
    Kind,
}

pub(crate) fn link(key: &str, arity: u32) -> Option<Json> {
    Some(match (key, arity) {
        ("JSON.from" | "JSON.array" | "JSON.object", 1) => Json::From,
        ("JSON.null", 0) => Json::Null,
        ("JSON.null?", 1) => Json::IsNull,
        ("JSON.get", 2) => Json::Get,
        ("JSON.at", 2) => Json::At,
        ("JSON.string", 1) => Json::String,
        ("JSON.int", 1) => Json::Int,
        ("JSON.float", 1) => Json::Float,
        ("JSON.bool", 1) => Json::Bool,
        ("JSON.list", 1) => Json::List,
        ("JSON.kind", 1) => Json::Kind,
        _ => return None,
    })
}

pub(crate) fn call_metered(entry: Json, args: &[Value], cost: &mut usize) -> Outcome {
    match (entry, args) {
        (Json::Null, []) => built(Value::nil().json_from()),
        (Json::From, [value]) => built(value.json_from_metered(cost)),
        (_, [value, rest @ ..]) => value
            .as_json()
            .map_or(WRONG, |node| access(entry, node, rest)),
        _ => WRONG,
    }
}

fn built(result: Result<Value, EncodeJsonError>) -> Outcome {
    match result {
        Ok(value) => Outcome::Done(value),
        Err(EncodeJsonError::Heap) => HEAP,
        Err(EncodeJsonError::NonFinite) => Outcome::FailAt(Code::RuntimeJsonEncode, 0),
        Err(EncodeJsonError::Invalid | EncodeJsonError::Sink) => WRONG,
    }
}

fn access(entry: Json, node: &JsonNode, rest: &[Value]) -> Outcome {
    match (entry, rest) {
        (Json::IsNull, []) => Outcome::Done(Value::bool(matches!(node, JsonNode::Null))),
        (Json::Kind, []) => {
            let name = match node {
                JsonNode::Null => "null",
                JsonNode::Bool(_) => "bool",
                JsonNode::Int(_) | JsonNode::BigInt(_) => "int",
                JsonNode::Float { .. } => "float",
                JsonNode::String(_) => "string",
                JsonNode::Array(_) => "array",
                JsonNode::Object(_) => "object",
            };
            Value::try_string(name).map_or(HEAP, Outcome::Done)
        }
        (Json::Get, [key]) => get(node, key),
        (Json::At, [index]) => at(node, index),
        (Json::String, []) => extract(
            node,
            matches!(node, JsonNode::String(_)),
            "expected a JSON string",
        ),
        (Json::Int, []) => extract(
            node,
            matches!(node, JsonNode::Int(_)),
            "expected a signed 64-bit JSON integer",
        ),
        (Json::Bool, []) => extract(
            node,
            matches!(node, JsonNode::Bool(_)),
            "expected a JSON boolean",
        ),
        (Json::List, []) => extract(
            node,
            matches!(node, JsonNode::Array(_)),
            "expected a JSON array",
        ),
        (Json::Float, []) => float(node),
        _ => WRONG,
    }
}

fn success(value: Value) -> Outcome {
    Value::try_result(true, value).map_or(HEAP, Outcome::Done)
}

fn failure(text: &str) -> Outcome {
    Value::try_string(text).map_or(HEAP, |message| Outcome::ErrorResult("json.decode", message))
}

fn extract(node: &JsonNode, expected: bool, message: &str) -> Outcome {
    if expected {
        node.try_value().map_or(HEAP, success)
    } else {
        failure(message)
    }
}

fn float(node: &JsonNode) -> Outcome {
    let value = match node {
        JsonNode::Int(value) => Some(*value as f64),
        JsonNode::Float { value, .. } => Some(*value),
        JsonNode::BigInt(text) => text.parse().ok(),
        _ => None,
    };
    value.filter(|value| value.is_finite()).map_or_else(
        || failure("expected a JSON number representable as a finite Float"),
        |value| success(Value::float(value)),
    )
}

fn get(node: &JsonNode, key: &Value) -> Outcome {
    let Some(text) = key.as_str() else {
        return WRONG;
    };
    let JsonNode::Object(members) = node else {
        return failure("expected a JSON object");
    };
    match members.get(key) {
        Ok(Some(value)) => success(value.clone()),
        Ok(None) => missing_key(text),
        Err(_) => WRONG,
    }
}

fn missing_key(key: &str) -> Outcome {
    const PREFIX: &str = "missing JSON key ";
    struct Size(usize);

    impl Write for Size {
        fn write_str(&mut self, text: &str) -> fmt::Result {
            self.0 = self.0.checked_add(text.len()).ok_or(fmt::Error)?;
            Ok(())
        }
    }

    let mut room = Size(PREFIX.len());
    if write_quoted(&mut room, key).is_err() {
        return HEAP;
    }
    let mut message = String::new();
    if message.try_reserve_exact(room.0).is_err() {
        return HEAP;
    }
    message.push_str(PREFIX);
    if write_quoted(&mut message, key).is_err() {
        return WRONG;
    }
    Value::try_owned_string(message)
        .map_or(HEAP, |message| Outcome::ErrorResult("json.decode", message))
}

fn at(node: &JsonNode, index: &Value) -> Outcome {
    let Some(index) = index.as_int() else {
        return WRONG;
    };
    let JsonNode::Array(items) = node else {
        return failure("expected a JSON array");
    };
    match usize::try_from(index)
        .ok()
        .and_then(|index| items.get(index))
    {
        Some(item) => success(item.clone()),
        None => failure("JSON array index is out of range"),
    }
}
