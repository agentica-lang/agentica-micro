//! `Range.*` of the profile except `each`, which calls a block. A range is two
//! bounds and a kind; it is never expanded unless `to_a` asks, and then only
//! up to `MAX_COUNT` values.

use micro_diag::Code;
use micro_value::{List, Value};

use crate::list::MAX_COUNT;
use crate::{HEAP, Outcome, WRONG};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rng {
    Size,
    ToA,
    Include,
    First,
    Last,
}

pub(crate) fn link(key: &str, arity: u32) -> Option<Rng> {
    Some(match (key, arity) {
        ("Range.size", 1) => Rng::Size,
        ("Range.to_a", 1) => Rng::ToA,
        ("Range.include?", 2) => Rng::Include,
        ("Range.first", 1) => Rng::First,
        ("Range.last", 1) => Rng::Last,
        _ => return None,
    })
}

/// How many values the range holds; `None` when that is no Int (the whole
/// span of Int, or one value short of it).
fn size(range: &Value) -> Option<u64> {
    let Some((first, last)) = range.range_bounds() else {
        return Some(0);
    };
    let gap = last.wrapping_sub(first).cast_unsigned();
    if gap >= i64::MAX.cast_unsigned() {
        return None;
    }
    Some(gap.wrapping_add(1))
}

pub(crate) fn call(entry: Rng, args: &[Value]) -> Outcome {
    let Some(range) = args.first().filter(|r| r.is_range()) else {
        return WRONG;
    };
    match entry {
        Rng::Size => size(range).map_or(Outcome::FailAt(Code::RuntimeIntegerOverflow, 1), |n| {
            Outcome::Done(Value::int(n.cast_signed()))
        }),
        Rng::Include => match args.get(1).and_then(Value::as_int) {
            None => WRONG,
            Some(x) => Outcome::Done(Value::bool(
                range
                    .range_bounds()
                    .is_some_and(|(first, last)| first <= x && x <= last),
            )),
        },
        Rng::First | Rng::Last => match range.range_bounds() {
            Some((first, last)) => {
                let end = if entry == Rng::First { first } else { last };
                Value::try_result(true, Value::int(end)).map_or(HEAP, Outcome::Done)
            }
            None => Value::try_string("the range is empty")
                .map_or(HEAP, |msg| Outcome::ErrorResult("argument", msg)),
        },
        Rng::ToA => match size(range).map(usize::try_from) {
            Some(Ok(count)) if count <= MAX_COUNT => {
                let (first, last) = range.range_bounds().unwrap_or((0, -1));
                List::try_build(count, (first..=last).map(Value::int))
                    .and_then(Value::try_list)
                    .map_or(HEAP, Outcome::Done)
            }
            _ => Outcome::FailAtWithMessage(
                Code::RuntimeInvalidCount,
                1,
                "to_a needs a range of at most 1048576 values",
            ),
        },
    }
}
