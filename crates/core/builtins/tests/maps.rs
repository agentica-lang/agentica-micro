#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
//! `Map.*` and `Set.*` on values: the scripts and the set rows of the Python
//! peer (`map_peer.py`), then what they cannot say: a wrong kind of argument,
//! a key that is neither an Int nor a String, a map left as it was.

use micro_builtins::{Env, Outcome, Stdin, link};
use micro_ports::{Clock, Console, Memory, StdinRead, WriteError};
use micro_value::Value;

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

fn call(key: &str, args: &[Value]) -> Outcome {
    let entry = link(key, u32::try_from(args.len()).unwrap()).unwrap();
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

fn done(key: &str, args: &[Value]) -> Value {
    match call(key, args) {
        Outcome::Done(v) => v,
        other => panic!("{key}: {other:?}"),
    }
}

fn key(text: &str) -> Value {
    let (kind, rest) = text.split_at(1);
    if kind == "i" {
        return Value::int(rest.parse().unwrap());
    }
    let bytes: Vec<u8> = (0..rest.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&rest[i..i + 2], 16).unwrap())
        .collect();
    Value::try_string(&String::from_utf8(bytes).unwrap()).unwrap()
}

fn keys(text: &str) -> Vec<Value> {
    text.split(' ').filter(|k| *k != "-").map(key).collect()
}

fn debug(v: &Value) -> String {
    let mut out = String::new();
    v.write_debug(&mut out).unwrap();
    out
}

fn list_of(items: &[Value]) -> Value {
    Value::try_list(micro_value::List::try_build(items.len(), items.iter().cloned()).unwrap())
        .unwrap()
}

fn rows(file: &str) -> Vec<Vec<String>> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../fixtures/builtins")
        .join(file);
    std::fs::read_to_string(path)
        .unwrap()
        .lines()
        .filter(|l| !l.starts_with('#'))
        .map(|l| l.split('\t').map(String::from).collect())
        .collect()
}

#[test]
fn maps_agree_with_the_python_dict() {
    for row in rows("map.tsv") {
        let mut map = Value::try_map(micro_value::Map::new()).unwrap();
        for op in row[0].split(' ') {
            map = match op.split_at(1) {
                ("p", rest) => {
                    let (k, v) = rest.split_once('=').unwrap();
                    done("Map.put", &[map, key(k), Value::int(v.parse().unwrap())])
                }
                (_, rest) => done("Map.delete", &[map, key(rest)]),
            };
        }
        let pairs: Vec<(&str, &str)> = row[1]
            .split(' ')
            .filter(|p| !p.is_empty())
            .map(|p| p.split_once('=').unwrap())
            .collect();
        let ks: Vec<Value> = pairs.iter().map(|(k, _)| key(k)).collect();
        let vs: Vec<Value> = pairs
            .iter()
            .map(|(_, v)| Value::int(v.parse().unwrap()))
            .collect();
        assert_eq!(
            debug(&done("Map.keys", &[map.clone()])),
            debug(&list_of(&ks))
        );
        assert_eq!(
            debug(&done("Map.values", &[map.clone()])),
            debug(&list_of(&vs))
        );
        let len = i64::try_from(pairs.len()).unwrap();
        assert_eq!(done("Map.size", &[map.clone()]).as_int(), Some(len));
        let text = pairs
            .iter()
            .map(|(k, v)| format!("{}: {v}", debug(&key(k))))
            .collect::<Vec<_>>()
            .join(", ");
        assert_eq!(debug(&map), format!("{{{text}}}"));
        let (missing, fallback) = (Value::try_string("absent").unwrap(), Value::int(-7));
        let args = [map.clone(), missing.clone(), fallback.clone()];
        assert_eq!(done("Map.get", &args).as_int(), Some(-7));
        assert_eq!(
            done("Map.has_key?", &[map.clone(), missing]).as_bool(),
            Some(false)
        );
        for (k, v) in &ks.iter().zip(&vs).collect::<Vec<_>>() {
            let present = done("Map.has_key?", &[map.clone(), (*k).clone()]);
            assert_eq!(present.as_bool(), Some(true));
            let args = [map.clone(), (*k).clone(), fallback.clone()];
            assert_eq!(done("Map.get", &args).as_int(), v.as_int());
            let rest = done("Map.delete", &[map.clone(), (*k).clone()]);
            assert_eq!(done("Map.size", &[rest]).as_int(), Some(len - 1));
        }
        assert_eq!(done("Map.size", &[map]).as_int(), Some(len));
    }
}

#[test]
fn sets_agree_with_the_python_peer() {
    let rows = rows("set.tsv");
    assert_eq!(rows.len(), 60);
    for row in rows {
        let (a, b, x) = (
            done("Set.new", &[list_of(&keys(&row[0]))]),
            done("Set.new", &[list_of(&keys(&row[1]))]),
            key(&row[2]),
        );
        let set_of = |v: Value| debug(&done("Set.to_a", &[v]));
        let list_text = |text: &str| debug(&list_of(&keys(text)));
        assert_eq!(set_of(a.clone()), list_text(&row[3]), "new {row:?}");
        let empty = done("Set.empty?", std::slice::from_ref(&a))
            .as_bool()
            .unwrap();
        assert_eq!(empty.to_string(), row[4]);
        let size = done("Set.size", std::slice::from_ref(&a)).as_int().unwrap();
        assert_eq!(size, i64::try_from(keys(&row[3]).len()).unwrap());
        let added = done("Set.add", &[a.clone(), x.clone()]);
        assert_eq!(set_of(added), list_text(&row[5]), "add {row:?}");
        let deleted = done("Set.delete", &[a.clone(), x.clone()]);
        assert_eq!(set_of(deleted), list_text(&row[6]), "delete {row:?}");
        let has = done("Set.include?", &[a.clone(), x]).as_bool().unwrap();
        assert_eq!(has.to_string(), row[7]);
        for (op, expected) in [
            ("Set.union", &row[8]),
            ("Set.intersection", &row[9]),
            ("Set.difference", &row[10]),
        ] {
            let out = done(op, &[a.clone(), b.clone()]);
            assert_eq!(set_of(out), list_text(expected), "{op} {row:?}");
        }
        let subset = done("Set.subset?", &[a.clone(), b.clone()]).as_bool();
        assert_eq!(subset.unwrap().to_string(), row[11]);
        assert!(debug(&a).starts_with("Set["));
    }
}

#[test]
fn a_map_in_use_is_not_changed() {
    let map = done(
        "Map.put",
        &[
            Value::try_map(micro_value::Map::new()).unwrap(),
            Value::int(1),
            Value::try_string("a").unwrap(),
        ],
    );
    let before = debug(&map);
    let _ = done("Map.put", &[map.clone(), Value::int(2), Value::nil()]);
    let _ = done("Map.put", &[map.clone(), Value::int(1), Value::nil()]);
    let _ = done("Map.delete", &[map.clone(), Value::int(1)]);
    assert_eq!(debug(&map), before);
    assert_eq!(before, "{1: \"a\"}");
}

#[test]
fn a_wrong_kind_is_an_internal_error() {
    let map = Value::try_map(micro_value::Map::new()).unwrap();
    let set = Value::try_set(micro_value::Map::new()).unwrap();
    let rows: Vec<(&str, Vec<Value>)> = vec![
        ("Map.put", vec![set.clone(), Value::int(1), Value::nil()]),
        (
            "Map.put",
            vec![map.clone(), Value::float(1.0), Value::nil()],
        ),
        ("Map.put", vec![map.clone(), Value::nil(), Value::nil()]),
        (
            "Map.get",
            vec![map.clone(), Value::bool(true), Value::nil()],
        ),
        ("Map.has_key?", vec![map.clone(), Value::float(0.5)]),
        ("Map.delete", vec![map.clone(), Value::float(0.5)]),
        ("Map.size", vec![set.clone()]),
        ("Map.keys", vec![Value::int(1)]),
        ("Set.add", vec![map.clone(), Value::int(1)]),
        ("Set.add", vec![set.clone(), Value::float(1.0)]),
        ("Set.new", vec![map.clone()]),
        (
            "Set.new",
            vec![list_of(&[Value::int(1), Value::float(1.0)])],
        ),
        ("Set.union", vec![set.clone(), map.clone()]),
        ("Map.get.optional", vec![set.clone(), Value::int(1)]),
        ("Set.intersection", vec![set.clone(), map.clone()]),
        ("Set.union", vec![map.clone(), set.clone()]),
        ("Set.intersection", vec![map.clone(), set.clone()]),
        ("Set.difference", vec![map.clone(), set.clone()]),
        ("Set.difference", vec![set.clone(), map.clone()]),
        ("Set.subset?", vec![set.clone(), Value::nil()]),
        ("Set.to_a", vec![map]),
    ];
    for (key, args) in rows {
        match call(key, &args) {
            Outcome::Fail(code) => assert_eq!(code.as_str(), "RUNTIME-INTERNAL", "{key}"),
            other => panic!("{key}: {other:?}"),
        }
    }
}

#[test]
fn get_optional_gives_some_of_the_value_or_none() {
    let map = Value::try_map(
        micro_value::Map::new()
            .try_put(Value::int(1), Value::try_string("a").unwrap())
            .unwrap()
            .try_put(Value::try_string("k").unwrap(), Value::nil())
            .unwrap(),
    )
    .unwrap();
    let get = |k: Value| match call("Map.get.optional", &[map.clone(), k]) {
        Outcome::Optional(found) => Some(found.map(|v| debug(&v))),
        Outcome::Fail(code) => {
            assert_eq!(code.as_str(), "RUNTIME-INTERNAL");
            None
        }
        other => panic!("{other:?}"),
    };
    assert_eq!(get(Value::int(1)), Some(Some("\"a\"".to_string())));
    assert_eq!(
        get(Value::try_string("k").unwrap()),
        Some(Some("nil".to_string()))
    );
    assert_eq!(get(Value::int(2)), Some(None));
    assert_eq!(get(Value::float(1.0)), None);
}
