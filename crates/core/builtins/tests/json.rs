#![allow(clippy::disallowed_macros, clippy::panic, clippy::unwrap_used)]

use std::fmt::Write as _;

use micro_builtins::{Env, Outcome, Stdin, link};
use micro_diag::Code;
use micro_testkit::{Counting, FakeHost};
use micro_value::{JsonNode, List, Map, Value};

#[global_allocator]
static COUNTING: Counting = Counting;

fn parse(text: &str) -> Outcome {
    link("JSON.parse", 1).unwrap().call(
        &[Value::try_string(text).unwrap()],
        &mut FakeHost::default(),
        &mut Env {
            program_name: "",
            stdin: &mut Stdin::default(),
        },
    )
}

fn try_encode(value: &Value) -> Outcome {
    let mut host = FakeHost::default();
    let mut stdin = Stdin::default();
    link("JSON.encode", 1).unwrap().call(
        std::slice::from_ref(value),
        &mut host,
        &mut Env {
            program_name: "",
            stdin: &mut stdin,
        },
    )
}

fn encode(value: &Value) -> Value {
    let Outcome::Done(text) = try_encode(value) else {
        panic!("expected successful encoding");
    };
    text
}

fn parsed(text: &str) -> Value {
    let Outcome::Done(result) = parse(text) else {
        panic!("expected successful parse for {text}");
    };
    let (ok, value) = result.as_result().unwrap();
    assert!(ok);
    value.clone()
}

fn error(text: &str, message: &str) {
    let Outcome::ErrorResult(kind, value) = parse(text) else {
        panic!("expected a parse error for {text:?}");
    };
    assert_eq!(kind, "json.parse");
    assert_eq!(value.as_str().unwrap(), format!("JSON.parse: {message}"));
}

#[test]
fn syntax_errors_match_the_c_vm() {
    for (texts, message) in [
        (&["", " \t\r\n"][..], "expected a JSON value"),
        (
            &[
                "[1,]",
                "truex",
                "nullnull",
                "[01]",
                "-",
                "1.",
                ".5",
                "1e+",
                r#""\ud800""#,
                r#""\udc00""#,
                r#""\ud800\u0041""#,
                r#""\x""#,
                "{\"a\" 1}",
                "{1:2}",
                "[1e400",
                "[1e400,]",
                "\u{feff}1",
            ],
            "invalid JSON",
        ),
        (
            &[
                "[1] x",
                "1 2",
                "01",
                "true-",
                "\"a\"\"b\"",
                "1e400 x",
                "[1e400]x",
            ],
            "unexpected content after the JSON value",
        ),
        (
            &[
                "1e400",
                "[-1e400]",
                "{\"a\":[1e999]}",
                "1.7976931348623159e308",
            ],
            "JSON number is not finite",
        ),
        (
            &["\"a\u{1}\"", "x \"\u{1f}\"", "\"\\\"\n\"", "[] \"\t"],
            "unescaped control character in a JSON string",
        ),
    ] {
        for text in texts {
            error(text, message);
        }
    }

    let document = r#"{"k":[true,false,null,"\ud835\udd38","a\n",[-10.25e+2],{}]}"#;
    error("", "expected a JSON value");
    for end in 1..document.len() {
        error(document.get(..end).unwrap(), "invalid JSON");
    }
    parsed(document);
}

fn projection(value: &Value, out: &mut String) {
    match value.as_json().unwrap() {
        JsonNode::Null => out.push('n'),
        JsonNode::Bool(b) => out.push(if *b { 't' } else { 'f' }),
        JsonNode::Int(n) => write!(out, "i{n}").unwrap(),
        JsonNode::BigInt(text) => write!(out, "b{text}").unwrap(),
        JsonNode::Float { value, .. } => write!(out, "d{:016x}", value.to_bits()).unwrap(),
        JsonNode::String(text) => string(text, out),
        JsonNode::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                projection(item, out);
            }
            out.push(']');
        }
        JsonNode::Object(map) => {
            out.push('{');
            for (index, entry) in map.entries().unwrap().iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                string(entry.key().as_str().unwrap(), out);
                out.push(':');
                projection(entry.value(), out);
            }
            out.push('}');
        }
    }
}

fn string(text: &str, out: &mut String) {
    out.push('s');
    for byte in text.bytes() {
        write!(out, "{byte:02x}").unwrap();
    }
}

#[test]
fn documents_match_the_python_decoder() {
    let rows = include_str!("../../../../fixtures/builtins/json.tsv");
    assert!(!rows.is_empty());
    for row in rows.lines() {
        let (source, expected) = row.split_once('\t').unwrap();
        let (expected, canonical) = expected.split_once('\t').unwrap();
        let value = parsed(source);
        let mut actual = String::new();
        projection(&value, &mut actual);
        assert_eq!(actual, expected, "{source}");
        assert_eq!(encode(&value).as_str(), Some(canonical), "{source}");
        assert_eq!(encode(&parsed(canonical)).as_str(), Some(canonical));
    }
}

#[test]
fn a_hundred_thousand_levels_parse_compare_encode_and_drop_on_a_small_stack() {
    std::thread::Builder::new()
        .stack_size(64 * 1024)
        .spawn(|| {
            let text = format!("{}null{}", "[".repeat(100_000), "]".repeat(100_000));
            let root = parsed(&text);
            let mut node = &root;
            for _ in 0..100_000 {
                let JsonNode::Array(items) = node.as_json().unwrap() else {
                    panic!("expected an array");
                };
                node = items.first().unwrap();
            }
            assert!(matches!(node.as_json(), Some(JsonNode::Null)));
            let prefix = "[{\"left\":0,\"right\":".repeat(50_000);
            let reversed = "[{\"right\":".repeat(50_000);
            let suffix = "}]".repeat(50_000);
            let reversed_suffix = ",\"left\":0.0}]".repeat(50_000);
            let left = parsed(&format!("{prefix}1{suffix}"));
            let right = parsed(&format!("{reversed}1.0{reversed_suffix}"));
            let different = parsed(&format!("{reversed}2.0{reversed_suffix}"));
            assert_eq!(left.deep_equal(&right), Some(true));
            assert_eq!(left.deep_equal(&different), Some(false));
            assert_eq!(encode(&root).as_str(), Some(text.as_str()));
            assert_eq!(
                encode(&right).as_str(),
                Some(format!("{reversed}1.0{reversed_suffix}").as_str()),
            );
            drop(root);
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn binary32_rounding_matches_the_pinned_c_decoder() {
    let source = "1.0000000596046447753906250000000001";
    let root = parsed(source);
    let Some(JsonNode::Float { rounded, .. }) = root.as_json() else {
        panic!("expected a Float");
    };
    assert_eq!(rounded.to_bits(), 0x3f80_0001);
}

#[test]
fn number_and_escape_text_match_the_pinned_c_encoder() {
    let rows = include_str!("../../../../fixtures/builtins/json-encode-pinned.tsv");
    assert!(!rows.is_empty());
    for row in rows.lines() {
        let (source, expected) = row.split_once('\t').unwrap();
        assert_eq!(encode(&parsed(source)).as_str(), Some(expected), "{source}");
    }
}

#[test]
fn failed_encode_frees_all_temporary_allocations() {
    let nested = parsed(r#"{"a":[{"b":"hello\nworld","c":["x","y",{"d":"value"}]}]}"#);
    let baseline = Counting::live();
    let mut limit = 0usize;
    loop {
        let outcome = Counting::with_limit(limit, || try_encode(&nested));
        match outcome {
            Outcome::Done(text) => {
                drop(text);
                assert_eq!(Counting::live(), baseline);
                break;
            }
            Outcome::FailAt(Code::RuntimeHeapLimit, 0) => {
                assert_eq!(Counting::live(), baseline, "leaked at limit {limit}");
            }
            other => panic!("unexpected outcome at limit {limit}: {other:?}"),
        }
        limit = limit.saturating_add(1);
    }
    assert!(limit > 0);

    let mut deep_nan = Value::float(f64::NAN);
    let key = Value::try_string("k").unwrap();
    for level in 0..20 {
        deep_nan = if level % 2 == 0 {
            Value::try_list(List::try_build(1, [deep_nan].into_iter()).unwrap()).unwrap()
        } else {
            Value::try_map(Map::new().try_put(key.clone(), deep_nan).unwrap()).unwrap()
        };
    }
    let baseline = Counting::live();
    let outcome = try_encode(&deep_nan);
    assert!(
        matches!(outcome, Outcome::FailAt(Code::RuntimeJsonEncode, 0)),
        "expected non-finite error, got {outcome:?}"
    );
    assert_eq!(Counting::live(), baseline);
}
