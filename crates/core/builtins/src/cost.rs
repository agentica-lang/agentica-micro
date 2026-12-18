use micro_value::{JsonNode, Value};

use crate::{Builtin, Coll, Fmt, Input, Json, Lst, Outcome, Rng, Str, bytes};

pub(crate) fn sized(entry: Builtin) -> bool {
    if let Builtin::Bytes(entry) = entry {
        return bytes::sized(entry);
    }
    let sized_std = matches!(
        entry,
        Builtin::Puts
            | Builtin::Print
            | Builtin::Warn
            | Builtin::Input(Input::Gets | Input::GetsBang | Input::Read)
            | Builtin::List(Lst::Repeat | Lst::Take | Lst::Drop | Lst::Reverse)
            | Builtin::Coll(
                Coll::Keys
                    | Coll::Values
                    | Coll::SetNew
                    | Coll::SetToA
                    | Coll::Union
                    | Coll::Intersection
                    | Coll::Difference
                    | Coll::Subset
            )
            | Builtin::Range(Rng::ToA)
            | Builtin::Str(
                Str::Upcase
                    | Str::Downcase
                    | Str::Trim
                    | Str::Split
                    | Str::Join
                    | Str::Contains
                    | Str::Replace
                    | Str::IndexOf
                    | Str::Compare
                    | Str::Reverse
                    | Str::ToInt
                    | Str::ToIntBang
                    | Str::ToFloat
                    | Str::ToFloatBang
                    | Str::Multiply
            )
            | Builtin::Format(Fmt::Text)
            | Builtin::JsonParse
            | Builtin::Json(Json::Get | Json::List)
    );
    #[cfg(feature = "http")]
    {
        sized_std || matches!(entry, Builtin::Codec(_))
    }
    #[cfg(not(feature = "http"))]
    sized_std
}

pub(crate) fn units(mut value: &Value) -> usize {
    while let Some((_, child)) = value.as_result() {
        value = child;
    }
    if let Some(list) = value.as_list() {
        list.len()
    } else if let Some(map) = value.as_map().or_else(|| value.as_set()) {
        map.len()
    } else if let Some(JsonNode::Object(map)) = value.as_json() {
        map.len()
    } else {
        value.byte_units()
    }
}

pub(crate) fn outcome_units(outcome: &Outcome) -> usize {
    match outcome {
        Outcome::Done(value) => units(value),
        _ => 0,
    }
}

pub(crate) fn sort(items: usize) -> usize {
    let rounds = usize::BITS.saturating_sub(items.saturating_sub(1).leading_zeros());
    items.saturating_mul(usize::try_from(rounds).unwrap_or(usize::MAX))
}

pub(crate) fn list_work(entry: Builtin, args: &[Value]) -> usize {
    match (entry, args) {
        (Builtin::List(Lst::Sort), [items]) => sort(units(items)),
        (Builtin::List(Lst::Concat), [left, right]) if units(right) > 32 => {
            units(left).saturating_add(units(right)).saturating_mul(2)
        }
        _ => 0,
    }
}
