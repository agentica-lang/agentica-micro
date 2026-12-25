#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(clippy::unwrap_used, clippy::panic)]
//! `Builtin::call_in_place` is the same call as `call_metered`: the value and
//! the units are equal, and where it gives nothing, a full heap included, the
//! arguments stay.

use micro_builtins::{Env, Outcome, Stdin, link};
use micro_testkit::{Counting, FakeHost};
use micro_value::{List, Map, TextCursor, Value};

#[global_allocator]
static COUNTING: Counting = Counting;

fn list(items: &[i64]) -> Value {
    let items = List::try_build(items.len(), items.iter().map(|n| Value::int(*n)));
    Value::try_list(items.unwrap()).unwrap()
}

fn map(key: &Value) -> Value {
    Value::try_map(Map::new().try_put(key.clone(), Value::int(7)).unwrap()).unwrap()
}

fn debug(values: &[Value]) -> Vec<String> {
    let text = |value: &Value| {
        let mut out = String::new();
        value.write_debug(&mut out).unwrap();
        out
    };
    values.iter().map(text).collect()
}

#[test]
fn the_short_way_gives_what_the_long_way_gives() {
    let (int, float) = (Value::int, Value::float);
    let long = Value::try_string(&"k".repeat(640)).unwrap();
    let given: [(&str, Vec<Value>, usize); 14] = [
        ("Int.abs", vec![int(-3)], 0),
        ("Int.clamp", vec![int(9), int(0), int(5)], 0),
        ("Float.from_int", vec![int(3)], 0),
        ("Float.to_int", vec![float(2.5)], 0),
        ("Math.sqrt", vec![float(2.0)], 0),
        ("UInt64.bit_not", vec![Value::uint64(1)], 0),
        ("List.size", vec![list(&[1, 2])], 0),
        ("List.at", vec![list(&[1, 2]), int(1)], 0),
        ("List.append", vec![list(&[1; 40]), int(3)], 0),
        ("List.set", vec![list(&[1; 40]), int(3), int(3)], 0),
        ("Map.size", vec![map(&long)], 0),
        ("Map.has_key?", vec![map(&long), long.clone()], 10),
        ("Map.get", vec![map(&long), long.clone(), int(0)], 10),
        ("Map.put", vec![map(&int(1)), long.clone(), int(0)], 10),
    ];
    let none = [
        ("Int.abs", vec![int(i64::MIN)], 0),
        ("Int.pow", vec![int(2), int(-1)], 0),
        ("Float.to_int", vec![float(f64::NAN)], 0),
        ("Math.sqrt", vec![float(-1.0)], 0),
        ("List.set", vec![list(&[1, 2]), int(2), int(0)], 0),
        ("Map.get", vec![map(&int(1)), float(1.0), int(0)], 0),
        ("List.take", vec![list(&[1, 2]), int(1)], 0),
        ("Map.keys", vec![map(&int(1))], 0),
    ];
    let rows = given.iter().map(|row| (row, true));
    for ((key, args, units), short) in rows.chain(none.iter().map(|row| (row, false))) {
        let entry = link(key, u32::try_from(args.len()).unwrap()).unwrap();
        let mut window = args.clone();
        let spent = entry.call_in_place(&mut window);
        if !short {
            assert_eq!(spent, None, "{key}");
            assert_eq!(debug(&window), debug(args), "{key}");
            continue;
        }
        let mut env = Env {
            program_name: "",
            stdin: &mut Stdin::default(),
            cursor: &mut TextCursor::default(),
        };
        let mut metered = 0;
        let outcome = entry.call_metered(args, &mut FakeHost::new(), &mut env, &mut metered);
        let Outcome::Done(value) = outcome else {
            panic!("{key}: {outcome:?}");
        };
        assert_eq!(debug(&window[..1]), debug(&[value]), "{key}");
        assert_eq!(debug(&window[1..]), debug(&args[1..]), "{key}");
        assert_eq!((spent, metered), (Some(*units), *units), "{key}");
    }
}

/// Every room that is too small, up to the first that is enough.
#[test]
fn a_full_heap_gives_nothing_and_keeps_the_arguments() {
    let long = Value::try_string(&"k".repeat(640)).unwrap();
    let rows = [
        ("List.append", vec![list(&[1; 40]), Value::int(3)]),
        ("Map.put", vec![map(&Value::int(1)), long, Value::int(0)]),
    ];
    for (key, mut window) in rows {
        let entry = link(key, u32::try_from(window.len()).unwrap()).unwrap();
        let given = debug(&window);
        let mut room = 0;
        loop {
            let before = Counting::live();
            let spent = Counting::with_limit(room, || entry.call_in_place(&mut window));
            if spent.is_some() {
                break;
            }
            assert_eq!(Counting::live(), before, "{key} with {room} bytes");
            assert_eq!(debug(&window), given, "{key} with {room} bytes");
            room += 8;
        }
        assert!(room > 0, "{key} asked for no memory");
    }
}
