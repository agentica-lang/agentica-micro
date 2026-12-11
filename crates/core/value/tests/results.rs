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
            .map(|(k, v)| (Value::string(*k), Value::string(*v)));
        let details = Value::map(Map::try_build(details.len(), pairs).unwrap());
        let fields = [
            Value::string(kind),
            Value::string(message),
            self.maybe(code.map(Value::int)),
            details,
            self.maybe(cause),
            Value::string(place),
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
    let bad = Value::result(false, kit.plain("plain"));
    let db = kit.error("m", "db.x", Some(19), &[], None, "p.agc:2:2");
    let failed = Value::result(false, db.clone());
    assert_eq!(debug(&Value::result(true, Value::int(1))), "ok(1)");
    assert_eq!(debug(&Value::result(true, Value::void())), "ok()");
    assert_eq!(debug(&bad), "error(\"plain\")");
    assert_eq!(debug(&failed), "error(\"m\", kind: \"db.x\", code: 19)");
    assert_eq!(debug(&db), "error(\"m\", kind: \"db.x\", code: 19)");
    let both = Value::list(List::from(vec![bad.clone(), failed.clone()]));
    assert_eq!(
        debug(&both),
        "[error(\"plain\"), error(\"m\", kind: \"db.x\", code: 19)]"
    );
    // an error that is only a String, as without the Error record
    let string_error = Value::result(false, Value::string("say \"hi\""));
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
    assert_eq!(debug(&Value::result(false, outer.clone())), expected);
    assert_eq!(debug(&outer), expected);
    let pair = Value::list(List::from(vec![outer, db]));
    assert_eq!(
        debug(&pair),
        format!("[{expected}, error(\"m\", kind: \"db.x\", code: 19)]")
    );

    let inner = Value::result(false, kit.plain("in ok"));
    assert_eq!(debug(&Value::result(true, inner)), "ok(error(\"in ok\"))");
    let nested = Value::result(
        true,
        Value::list(List::from(vec![
            Value::result(true, Value::int(1)),
            Value::result(false, Value::string("z")),
        ])),
    );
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
        text(&Value::result(false, db)).as_deref(),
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
    let ok = |n| Value::result(true, Value::int(n));
    let equal = |a: &Value, b: &Value| a.deep_equal(b);
    assert_eq!(equal(&ok(1), &ok(1)), Some(true));
    assert_eq!(equal(&ok(1), &ok(2)), Some(false));
    assert_eq!(
        equal(&ok(1), &Value::result(false, Value::int(1))),
        Some(false)
    );
    assert_eq!(equal(&ok(1), &Value::int(1)), Some(false));
    assert_eq!(
        equal(
            &Value::result(true, Value::void()),
            &Value::result(true, Value::void())
        ),
        Some(true)
    );
    let here = Value::result(
        false,
        kit.error("m", "db.x", Some(19), &[], None, "a.agc:1:1"),
    );
    let there = Value::result(
        false,
        kit.error("m", "db.x", Some(19), &[], None, "b.agc:9:9"),
    );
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
        assert_eq!(equal(&here, &Value::result(false, other)), Some(false));
    }
    // a failed String and a failed Error are not the same value
    assert_eq!(
        equal(&Value::result(false, Value::string("m")), &here),
        Some(false)
    );
}

#[test]
fn a_chain_of_two_hundred_thousand_results_drops_compares_and_prints_flat() {
    thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(|| {
            const DEPTH: usize = 200_000;
            let probe: Rc<str> = Rc::from("probe");
            let chain =
                |leaf: Value| (0..DEPTH).fold(leaf, |inner, k| Value::result(k % 3 != 0, inner));
            let (a, b) = (chain(Value::int(0)), chain(Value::string(probe.clone())));
            assert_eq!(a.deep_equal(&chain(Value::int(1))), Some(false));
            assert_eq!(a.deep_equal(&a.clone()), Some(true));
            let shown = debug(&a);
            assert!(shown.starts_with("error(ok(") || shown.starts_with("ok(error("));
            assert_eq!(shown.len() > DEPTH, true);
            assert_eq!(Rc::strong_count(&probe), 2);
            drop(b);
            assert_eq!(Rc::strong_count(&probe), 1);
        })
        .unwrap()
        .join()
        .unwrap();
}
