#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::arithmetic_side_effects
)]
//! `Map` against the Python peer (`map_peer.py`): the hashes of the keys and
//! the entries, in order, after scripts of puts and deletes; and against a
//! vector model on random scripts, with every older version kept and found
//! unchanged at the end.

use micro_value::{Map, Value, key_hash};

fn key(text: &str) -> Value {
    let (kind, rest) = text.split_at(1);
    match kind {
        "i" => Value::int(rest.parse().unwrap()),
        _ => {
            let bytes: Vec<u8> = (0..rest.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&rest[i..i + 2], 16).unwrap())
                .collect();
            Value::try_string(&String::from_utf8(bytes).unwrap()).unwrap()
        }
    }
}

fn text(key: &Value) -> String {
    match key.as_int() {
        Some(n) => format!("i{n}"),
        None => {
            let hex: String = key
                .as_str()
                .unwrap()
                .bytes()
                .map(|b| format!("{b:02x}"))
                .collect();
            format!("s{hex}")
        }
    }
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

fn entries(map: &Map) -> Vec<(String, i64)> {
    map.entries()
        .unwrap()
        .iter()
        .map(|e| (text(e.key()), e.value().as_int().unwrap()))
        .collect()
}

#[test]
fn the_hashes_agree_with_the_python_peer() {
    let rows = rows("hash.tsv");
    assert_eq!(rows.len(), 13 + 12);
    for row in rows {
        let hash = key_hash(&key(&row[0])).unwrap();
        assert_eq!(format!("{hash:016x}"), row[1], "{}", row[0]);
    }
    assert_eq!(key_hash(&Value::float(1.0)), None);
    assert_eq!(key_hash(&Value::nil()), None);
}

#[test]
fn the_scripts_agree_with_the_python_dict() {
    let rows = rows("map.tsv");
    assert_eq!(rows.len(), 7);
    for row in rows {
        let mut map = Map::new();
        for op in row[0].split(' ') {
            map = match op.split_at(1) {
                ("p", rest) => {
                    let (k, v) = rest.split_once('=').unwrap();
                    map.try_put(key(k), Value::int(v.parse().unwrap())).unwrap()
                }
                (_, rest) => map.try_delete(&key(rest)).unwrap(),
            };
        }
        let expected: Vec<(String, i64)> = row[1]
            .split(' ')
            .filter(|p| !p.is_empty())
            .map(|p| {
                let (k, v) = p.split_once('=').unwrap();
                (k.to_string(), v.parse().unwrap())
            })
            .collect();
        assert_eq!(map.len(), expected.len());
        assert_eq!(entries(&map), expected);
        for (k, v) in &expected {
            assert_eq!(map.get(&key(k)).unwrap().and_then(Value::as_int), Some(*v));
        }
    }
}

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % n
    }
}

/// The order of insertion by hand: a vector of pairs.
fn put(model: &mut Vec<(String, i64)>, k: &str, v: i64) {
    match model.iter_mut().find(|(name, _)| name == k) {
        Some(entry) => entry.1 = v,
        None => model.push((k.to_string(), v)),
    }
}

#[test]
fn every_version_stays_as_it_was() {
    let mut rng = Rng(9);
    let names: Vec<String> = (0..300)
        .map(|i| {
            if i % 2 == 0 {
                format!("i{}", i * 31 - 150)
            } else {
                text(&Value::try_string(&format!("k{i}")).unwrap())
            }
        })
        .collect();
    let mut map = Map::new();
    let mut model: Vec<(String, i64)> = vec![];
    let mut versions: Vec<(Map, Vec<(String, i64)>)> = vec![];
    for step in 0..4000 {
        let k = &names[usize::try_from(rng.below(300)).unwrap()];
        if rng.below(10) < 3 {
            model.retain(|(name, _)| name != k);
            map = map.try_delete(&key(k)).unwrap();
        } else {
            put(&mut model, k, step);
            map = map.try_put(key(k), Value::int(step)).unwrap();
        }
        if step % 97 == 0 {
            versions.push((map.clone(), model.clone()));
        }
        assert_eq!(map.len(), model.len());
    }
    assert_eq!(entries(&map), model);
    for (old, expected) in &versions {
        assert_eq!(&entries(old), expected);
    }
    let mut drained = map.clone();
    for (k, _) in &model {
        drained = drained.try_delete(&key(k)).unwrap();
    }
    assert!(drained.is_empty());
    assert!(drained.entries().unwrap().is_empty());
    assert_eq!(entries(&map), model);
}

#[test]
fn a_key_of_another_kind_is_refused() {
    let map = Map::new().try_put(Value::int(1), Value::nil()).unwrap();
    for bad in [Value::float(1.0), Value::nil(), Value::bool(true)] {
        assert!(map.get(&bad).is_err());
        assert!(map.try_put(bad.clone(), Value::nil()).is_err());
        assert!(map.try_delete(&bad).is_err());
    }
    assert!(map.get(&Value::try_string("1").unwrap()).unwrap().is_none());
    assert!(map.try_delete(&Value::int(2)).unwrap().len() == 1);
}
