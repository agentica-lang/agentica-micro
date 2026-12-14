#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation
)]
//! `List.repeat`, `reverse`, `drop`, `concat` and `Range.to_a` of 16,384
//! items: the peak of memory they add is what the result holds (the items,
//! once) and a few per cent for its nodes, which the result keeps, and under a
//! limit smaller than that they fail with `RUNTIME-HEAP-LIMIT` instead of
//! aborting. A range of all Int, asked for its size, a member or its items,
//! allocates nothing. The keys and values of a map of 10,000 entries and the
//! elements of a set of as many are asked for the same way: a pointer per
//! entry for their order, then the list.

use micro_builtins::{Env, Outcome, Stdin, link};
use micro_ports::{Clock, Console, Memory, StdinRead, WriteError};
use micro_testkit::Counting;
use micro_value::{List, Map, Value};

#[global_allocator]
static COUNTING: Counting = Counting;

struct NoHost;

impl Clock for NoHost {
    fn now_ns(&self) -> u64 {
        0
    }
}

impl Memory for NoHost {
    fn available(&self) -> usize {
        usize::MAX
    }
}

impl Console for NoHost {
    fn write_stdout(&mut self, _: &[u8]) -> Result<(), WriteError> {
        Ok(())
    }

    fn write_stderr(&mut self, _: &[u8]) -> Result<(), WriteError> {
        Ok(())
    }

    fn read_stdin(&mut self, _: &mut [u8]) -> StdinRead {
        StdinRead::Eof
    }
}

const N: usize = 1 << 14;

fn call(key: &str, args: &[Value]) -> Outcome {
    let entry = link(key, args.len() as u32).unwrap();
    entry.call(
        args,
        &mut NoHost,
        &mut Env {
            program_name: "",
            stdin: &mut Stdin::default(),
            cursor: &mut micro_value::TextCursor::default(),
        },
    )
}

/// What the call adds at its peak, and its result.
fn peak_of(key: &str, args: &[Value]) -> (usize, Outcome) {
    Counting::peak_of(|| call(key, args))
}

fn is_heap_limit(out: &Outcome) -> bool {
    matches!(out, Outcome::FailAt(code, _) if code.as_str() == "RUNTIME-HEAP-LIMIT")
}

#[test]
fn a_big_list_is_built_once_and_a_limit_is_an_error() {
    a_huge_range_allocates_nothing();
    the_keys_of_a_big_map_are_asked_for();
    let big = Value::try_list(List::try_build(N, (0..N as i64).map(Value::int)).unwrap()).unwrap();
    let one = Value::int(7);
    let rows: [(&str, Vec<Value>, usize); 5] = [
        ("List.repeat", vec![one, Value::int(N as i64)], N),
        ("List.reverse", vec![big.clone()], N),
        ("List.drop", vec![big.clone(), Value::int(1)], N - 1),
        ("List.concat", vec![big.clone(), big.clone()], N),
        ("Range.to_a", vec![Value::range(0, N as i64 - 1, false)], N),
    ];
    for (key, args, items) in &rows {
        let asked = items * std::mem::size_of::<Value>();
        let before = Counting::live();
        let (extra, out) = peak_of(key, args);
        let kept = Counting::live() - before;
        assert!(matches!(out, Outcome::Done(_)), "{key}");
        assert!(kept >= asked, "{key} keeps {kept} of {asked}");
        assert!(kept <= asked + asked / 10, "{key} keeps {kept} of {asked}");
        assert!(extra <= asked + asked / 10, "{key}: {extra} of {asked}");
        drop(out);
        assert!(
            matches!(
                Counting::with_limit(asked + asked / 10, || call(key, args)),
                Outcome::Done(_)
            ),
            "{key} fits its size"
        );
        assert!(
            is_heap_limit(&Counting::with_limit(asked / 2, || call(key, args))),
            "{key} over the limit"
        );
    }
}

/// A range of the whole of Int is two ends: asking its size, a member or its
/// items allocates nothing, and the items are refused before any is made.
fn a_huge_range_allocates_nothing() {
    let huge = Value::range(i64::MIN, i64::MAX - 1, false);
    for (key, args) in [
        ("Range.size", vec![huge.clone()]),
        ("Range.include?", vec![huge.clone(), Value::int(0)]),
        ("Range.to_a", vec![huge.clone()]),
    ] {
        let (extra, _) = peak_of(key, &args);
        assert_eq!(extra, 0, "{key}");
    }
}

const ENTRIES: usize = 10_000;

fn the_keys_of_a_big_map_are_asked_for() {
    let mut map = Map::new();
    let mut set = Map::new();
    for n in 0..ENTRIES as i64 {
        map = map.try_put(Value::int(n), Value::int(n)).unwrap();
        set = set.try_put(Value::int(n), Value::nil()).unwrap();
    }
    let (map, set) = (Value::try_map(map).unwrap(), Value::try_set(set).unwrap());
    let order = ENTRIES * std::mem::size_of::<usize>();
    let items = ENTRIES * std::mem::size_of::<Value>();
    for (key, arg) in [("Map.keys", &map), ("Map.values", &map), ("Set.to_a", &set)] {
        let args = std::slice::from_ref(arg);
        let before = Counting::live();
        let (extra, out) = peak_of(key, args);
        let kept = Counting::live() - before;
        assert!(matches!(out, Outcome::Done(_)), "{key}");
        assert!(
            kept >= items && kept <= items + items / 10,
            "{key} keeps {kept}"
        );
        let peak = items + order;
        assert!(extra >= peak && extra <= peak + peak / 10, "{key}: {extra}");
        drop(out);
        for room in [order / 2, order + items / 2] {
            assert!(
                is_heap_limit(&Counting::with_limit(room, || call(key, args))),
                "{key} with room for {room}"
            );
        }
    }
    let half = ENTRIES as i64 / 2;
    let mut shifted = Map::new();
    for n in half..half + ENTRIES as i64 {
        shifted = shifted.try_put(Value::int(n), Value::nil()).unwrap();
    }
    let pair = [set.clone(), Value::try_set(shifted).unwrap()];
    let one = [
        set.clone(),
        Value::try_set(Map::new().try_put(Value::int(-1), Value::nil()).unwrap()).unwrap(),
    ];
    let (extra, out) = peak_of("Set.union", &one);
    assert!(extra < 64 * 1024, "a one-element union allocates {extra}");
    let Outcome::Done(joined) = out else {
        panic!("union of a big set and one element");
    };
    assert_eq!(joined.as_set().map(Map::len), Some(ENTRIES + 1));
    drop(joined);
    let items =
        [
            Value::try_list(List::try_build(ENTRIES, (0..ENTRIES as i64).map(Value::int)).unwrap())
                .unwrap(),
        ];
    let rows: [(&str, &[Value]); 5] = [
        ("Set.union", &pair),
        ("Set.intersection", &pair),
        ("Set.difference", &pair),
        ("Set.new", &items),
        ("Set.union", &[pair[1].clone(), pair[0].clone()]),
    ];
    for (key, args) in rows {
        for room in [order / 2, 2 * order] {
            let refused = is_heap_limit(&Counting::with_limit(room, || call(key, args)));
            assert!(refused, "{key} with room for {room}");
        }
    }
}

#[test]
fn bulk_list_growth_stops_at_the_actual_reservation_boundary() {
    let source =
        Value::try_list(List::try_build(N, (0..N as i64).map(Value::int)).unwrap()).unwrap();
    for (key, args) in [
        ("List.repeat", vec![Value::nil(), Value::int(N as i64)]),
        ("List.concat", vec![source.clone(), source.clone()]),
    ] {
        let baseline = Counting::live();
        let (room, result) = peak_of(key, &args);
        drop(result);
        assert_eq!(Counting::live(), baseline, "{key}");
        let result = Counting::with_limit(room - 1, || call(key, &args));
        assert!(is_heap_limit(&result), "{key}: {result:?}");
        assert_eq!(Counting::live(), baseline, "{key}");
        let result = Counting::with_limit(room, || call(key, &args));
        assert!(matches!(result, Outcome::Done(_)), "{key}");
        drop(result);
        assert_eq!(Counting::live(), baseline, "{key}");
    }
}

#[test]
fn map_growth_stops_at_the_actual_reservation_boundary() {
    let source = Value::try_list(List::try_build(256, (0..256).map(Value::int)).unwrap()).unwrap();
    let first = call("Set.new", std::slice::from_ref(&source));
    let Outcome::Done(first) = first else {
        panic!("{first:?}")
    };
    let second = call("Set.add", &[first.clone(), Value::int(256)]);
    let Outcome::Done(second) = second else {
        panic!("{second:?}")
    };
    let one = Value::int(0);
    let hash = micro_value::key_hash(&one).unwrap();
    let two = (1..)
        .map(Value::int)
        .find(|key| {
            let other = micro_value::key_hash(key).unwrap();
            other & 31 == hash & 31 && other & 1023 != hash & 1023
        })
        .unwrap();
    let map = Value::try_map(
        Map::new()
            .try_put(one.clone(), Value::int(10))
            .unwrap()
            .try_put(two, Value::int(20))
            .unwrap(),
    )
    .unwrap();
    for (key, args) in [
        ("Set.new", vec![source]),
        ("Set.union", vec![first.clone(), second]),
        ("Set.add", vec![first.clone(), Value::int(256)]),
        ("Set.delete", vec![first, Value::int(0)]),
        ("Map.delete", vec![map.clone(), one.clone()]),
        ("Map.put", vec![map, one, Value::int(30)]),
        (
            "Map.put",
            vec![
                Value::try_map(Map::new()).unwrap(),
                Value::int(1),
                Value::int(2),
            ],
        ),
    ] {
        let mut original = String::new();
        args[0].write_debug(&mut original).unwrap();
        let baseline = Counting::live();
        let (room, result) = peak_of(key, &args);
        drop(result);
        assert_eq!(Counting::live(), baseline, "{key}");
        for short in [room / 2, room - 1] {
            let result = Counting::with_limit(short, || call(key, &args));
            assert!(is_heap_limit(&result), "{key} at {short}: {result:?}");
            assert_eq!(Counting::live(), baseline, "{key}");
            let mut after = String::new();
            args[0].write_debug(&mut after).unwrap();
            assert_eq!(after, original, "{key}");
        }
        let result = Counting::with_limit(room, || call(key, &args));
        assert!(matches!(result, Outcome::Done(_)), "{key}");
        drop(result);
        assert_eq!(Counting::live(), baseline, "{key}");
    }
}

#[test]
#[cfg(target_pointer_width = "64")]
fn list_append_releases_partial_promotion() {
    let source =
        Value::try_list(List::try_build(1056, (0..1056).map(Value::int)).unwrap()).unwrap();
    let args = [source.clone(), Value::int(1056)];
    let baseline = Counting::live();
    let result = Counting::with_limit(119, || call("List.append", &args));
    assert!(is_heap_limit(&result));
    assert_eq!(Counting::live(), baseline);
    assert_eq!(source.as_list().unwrap().len(), 1056);
    assert!(
        source
            .as_list()
            .unwrap()
            .iter()
            .zip(0..1056)
            .all(|(item, n)| item.as_int() == Some(n))
    );
}

#[test]
fn list_set_and_take_stop_at_the_reservation_boundary() {
    let source =
        Value::try_list(List::try_build(1057, std::iter::repeat_n(Value::int(0), 1057)).unwrap())
            .unwrap();
    for (key, args) in [
        (
            "List.set",
            vec![source.clone(), Value::int(0), Value::int(1)],
        ),
        ("List.take", vec![source.clone(), Value::int(33)]),
    ] {
        let mut original = String::new();
        source.write_debug(&mut original).unwrap();
        let baseline = Counting::live();
        let (room, result) = peak_of(key, &args);
        drop(result);
        assert_eq!(Counting::live(), baseline, "{key}");
        for short in [room / 2, room - 1] {
            let result = Counting::with_limit(short, || call(key, &args));
            assert!(is_heap_limit(&result), "{key} at {short}: {result:?}");
            assert_eq!(Counting::live(), baseline, "{key}");
            let mut after = String::new();
            source.write_debug(&mut after).unwrap();
            assert_eq!(after, original, "{key}");
        }
        let result = Counting::with_limit(room, || call(key, &args));
        assert!(matches!(result, Outcome::Done(_)), "{key}");
        drop(result);
        assert_eq!(Counting::live(), baseline, "{key}");
    }
}
