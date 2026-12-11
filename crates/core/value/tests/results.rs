#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
//! Result values and the builtin `Error` record: the text, `Value.equal` and
//! the drop, and a chain of 200,000 on a small stack. The forms are those the
//! pinned C VM printed for the same values (`error("m", kind: "db.x", code:
//! 19)` and the others below).

use std::rc::Rc;
use std::thread;

use micro_value::{List, Map, StructType, Value, VariantType};

fn debug(v: &Value) -> String {
    let mut out = String::new();
    v.write_debug(&mut out).unwrap();
    out
}

fn text(v: &Value) -> Option<String> {
    let mut out = String::new();
    v.write_text(&mut out).ok().map(|()| out)
}

struct Kit {
    error: Rc<StructType>,
    none: Rc<VariantType>,
    some: Rc<VariantType>,
}

impl Kit {
    fn new() -> Self {
        let optional =
            |index, name, arity| VariantType::new(index, Rc::from("Optional"), name, arity, true);
        Self {
            error: StructType::new_error(0),
            none: optional(0, "None", 0),
            some: optional(1, "Some", 1),
        }
    }

    fn maybe(&self, value: Option<Value>) -> Value {
        match value {
            None => Value::try_variant(&self.none, [].into_iter()).unwrap(),
            Some(v) => Value::try_variant(&self.some, [v].into_iter()).unwrap(),
        }
    }

    /// An Error: its kind, message, code, details and cause, made at `place`.
    fn error(
        &self,
        message: &str,
        kind: &str,
        code: Option<i64>,
        details: &[(&str, &str)],
        cause: Option<Value>,
        place: &str,
    ) -> Value {
        let pairs = details
            .iter()
            .map(|(k, v)| (Value::try_string(k).unwrap(), Value::try_string(v).unwrap()));
        let details = Value::try_map(Map::try_build(pairs).unwrap()).unwrap();
        let fields = [
            Value::try_string(kind).unwrap(),
            Value::try_string(message).unwrap(),
            self.maybe(code.map(Value::int)),
            details,
            self.maybe(cause),
            Value::try_string(place).unwrap(),
        ];
        Value::try_struct(&self.error, fields.into_iter()).unwrap()
    }

    fn plain(&self, message: &str) -> Value {
        self.error(message, "error", None, &[], None, "p.agc:1:1")
    }
}

#[test]
fn ok_and_error_print_as_the_c_vm_does() {
    let kit = Kit::new();
    let bad = Value::try_result(false, kit.plain("plain")).unwrap();
    let db = kit.error("m", "db.x", Some(19), &[], None, "p.agc:2:2");
    let failed = Value::try_result(false, db.clone()).unwrap();
    assert_eq!(
        debug(&Value::try_result(true, Value::int(1)).unwrap()),
        "ok(1)"
    );
    assert_eq!(
        debug(&Value::try_result(true, Value::void()).unwrap()),
        "ok()"
    );
    assert_eq!(debug(&bad), "error(\"plain\")");
    assert_eq!(debug(&failed), "error(\"m\", kind: \"db.x\", code: 19)");
    assert_eq!(debug(&db), "error(\"m\", kind: \"db.x\", code: 19)");
    let both =
        Value::try_list(List::try_build(2, [bad.clone(), failed.clone()].into_iter()).unwrap())
            .unwrap();
    assert_eq!(
        debug(&both),
        "[error(\"plain\"), error(\"m\", kind: \"db.x\", code: 19)]"
    );
    // an error that is only a String, as without the Error record
    let string_error = Value::try_result(false, Value::try_string("say \"hi\"").unwrap()).unwrap();
    assert_eq!(debug(&string_error), "error(\"say \\\"hi\\\"\")");

    let outer = kit.error(
        "outer",
        "config",
        None,
        &[("k", "v"), ("j", "w")],
        Some(db.clone()),
        "p.agc:3:3",
    );
    let expected = "error(\"outer\", kind: \"config\", details: {\"k\": \"v\", \"j\": \"w\"}, \
                    cause: error(\"m\", kind: \"db.x\", code: 19))";
    assert_eq!(
        debug(&Value::try_result(false, outer.clone()).unwrap()),
        expected
    );
    assert_eq!(debug(&outer), expected);
    let pair = Value::try_list(List::try_build(2, [outer, db].into_iter()).unwrap()).unwrap();
    assert_eq!(
        debug(&pair),
        format!("[{expected}, error(\"m\", kind: \"db.x\", code: 19)]")
    );

    let inner = Value::try_result(false, kit.plain("in ok")).unwrap();
    assert_eq!(
        debug(&Value::try_result(true, inner).unwrap()),
        "ok(error(\"in ok\"))"
    );
    let nested_items = [
        Value::try_result(true, Value::int(1)).unwrap(),
        Value::try_result(false, Value::try_string("z").unwrap()).unwrap(),
    ];
    let nested = Value::try_result(
        true,
        Value::try_list(List::try_build(nested_items.len(), nested_items.into_iter()).unwrap())
            .unwrap(),
    )
    .unwrap();
    assert_eq!(debug(&nested), "ok([ok(1), error(\"z\")])");
}

#[test]
fn the_text_of_an_error_is_its_message() {
    let kit = Kit::new();
    let db = kit.error("m", "db.x", Some(19), &[], None, "p.agc:2:2");
    assert_eq!(text(&db).as_deref(), Some("m"));
    assert_eq!(db.error_message().and_then(Value::as_str), Some("m"));
    assert!(db.is_error());
    assert_eq!(
        text(&Value::try_result(false, db).unwrap()).as_deref(),
        Some("error(\"m\", kind: \"db.x\", code: 19)")
    );
    let not_error = Value::try_struct(
        &StructType::new(1, "Error", ["a"].into_iter()),
        [Value::int(1)].into_iter(),
    )
    .unwrap();
    assert!(!not_error.is_error());
    assert_eq!(debug(&not_error), "Error(a: 1)");
    assert!(not_error.error_message().is_none());
}

#[test]
fn results_are_equal_by_kind_and_value_and_an_error_ignores_its_place() {
    let kit = Kit::new();
    let ok = |n| Value::try_result(true, Value::int(n)).unwrap();
    let equal = |a: &Value, b: &Value| a.deep_equal(b);
    assert_eq!(equal(&ok(1), &ok(1)), Some(true));
    assert_eq!(equal(&ok(1), &ok(2)), Some(false));
    assert_eq!(
        equal(&ok(1), &Value::try_result(false, Value::int(1)).unwrap()),
        Some(false)
    );
    assert_eq!(equal(&ok(1), &Value::int(1)), Some(false));
    assert_eq!(
        equal(
            &Value::try_result(true, Value::void()).unwrap(),
            &Value::try_result(true, Value::void()).unwrap()
        ),
        Some(true)
    );
    let here = Value::try_result(
        false,
        kit.error("m", "db.x", Some(19), &[], None, "a.agc:1:1"),
    )
    .unwrap();
    let there = Value::try_result(
        false,
        kit.error("m", "db.x", Some(19), &[], None, "b.agc:9:9"),
    )
    .unwrap();
    assert_eq!(equal(&here, &there), Some(true));
    for other in [
        kit.error("n", "db.x", Some(19), &[], None, "a.agc:1:1"),
        kit.error("m", "db.y", Some(19), &[], None, "a.agc:1:1"),
        kit.error("m", "db.x", Some(20), &[], None, "a.agc:1:1"),
        kit.error("m", "db.x", Some(19), &[("a", "b")], None, "a.agc:1:1"),
        kit.error(
            "m",
            "db.x",
            Some(19),
            &[],
            Some(kit.plain("c")),
            "a.agc:1:1",
        ),
    ] {
        assert_eq!(
            equal(&here, &Value::try_result(false, other).unwrap()),
            Some(false)
        );
    }
    // a failed String and a failed Error are not the same value
    assert_eq!(
        equal(
            &Value::try_result(false, Value::try_string("m").unwrap()).unwrap(),
            &here
        ),
        Some(false)
    );
}

#[test]
fn a_chain_of_two_hundred_thousand_results_drops_compares_and_prints_flat() {
    thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(|| {
            const DEPTH: usize = 200_000;
            let probe = StructType::new(0, "Probe", core::iter::empty());
            let chain = |leaf: Value| {
                (0..DEPTH).fold(leaf, |inner, k| {
                    Value::try_result(k % 3 != 0, inner).unwrap()
                })
            };
            let (a, b) = (
                chain(Value::int(0)),
                chain(Value::try_struct(&probe, core::iter::empty()).unwrap()),
            );
            assert_eq!(a.deep_equal(&chain(Value::int(1))), Some(false));
            assert_eq!(a.deep_equal(&a.clone()), Some(true));
            let shown = debug(&a);
            assert!(shown.starts_with("error(ok(") || shown.starts_with("ok(error("));
            assert!(shown.len() > DEPTH);
            assert_eq!(Rc::strong_count(&probe), 2);
            drop(b);
            assert_eq!(Rc::strong_count(&probe), 1);
        })
        .unwrap()
        .join()
        .unwrap();
}
