use micro_value::{ParseJsonError, Value};

use crate::{HEAP, Outcome, WRONG};

pub(crate) fn parse(args: &[Value]) -> Outcome {
    let [arg] = args else {
        return WRONG;
    };
    let Some(text) = arg.as_str() else {
        return WRONG;
    };
    let message = match Value::parse_json(text) {
        Ok(node) => return Value::try_result(true, node).map_or(HEAP, Outcome::Done),
        Err(ParseJsonError::Heap) => return HEAP,
        Err(ParseJsonError::Empty) => "JSON.parse: expected a JSON value",
        Err(ParseJsonError::Invalid) => "JSON.parse: invalid JSON",
        Err(ParseJsonError::Trailing) => "JSON.parse: unexpected content after the JSON value",
        Err(ParseJsonError::Control) => "JSON.parse: unescaped control character in a JSON string",
        Err(ParseJsonError::NonFinite) => "JSON.parse: JSON number is not finite",
    };
    Value::try_string(message).map_or(HEAP, |message| Outcome::ErrorResult("json.parse", message))
}
