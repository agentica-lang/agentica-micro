#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(clippy::unwrap_used, clippy::panic, clippy::arithmetic_side_effects)]
//! `STRUCT`, `FIELD`, `STRUCT_WITH`, `ENUM`, `IS_VARIANT`, `PAYLOAD`,
//! `JUMP_VARIANT` and `NO_MATCH` on whole files built by `common`: the values
//! and their text, the jump table, a field or a payload that is not there, an
//! update of another struct, and the failure of a case with no arm.

mod common;

use common::*;
use micro_testkit::FakeHost;
use micro_vm::{Exit, Run, Status, Vm};

const TAG: &str = "err RUNTIME-INTERNAL span=0 steps=1";

const STRUCTS: &[(&str, &[&str])] = &[
    ("Point", &["x", "y"]),
    ("Other", &["x", "y"]),
    ("One", &["a"]),
    ("HttpWire.Header", &["name"]),
];
const ENUMS: &[(&str, &[(&str, u32)])] = &[
    ("Shape", &[("Circle", 1), ("Empty", 0), ("Pair", 2)]),
    ("Optional", &[("None", 0), ("Some", 1)]),
    ("LogRegistry.Level", &[("Info", 0)]),
];
const UPDATES: &[(u32, &[u32])] = &[(0, &[1]), (1, &[0])];

const SHAPES: Shapes = Shapes {
    structs: STRUCTS,
    enums: ENUMS,
    updates: UPDATES,
    builtins: &[],
};

/// Constants 1, 2 and 9 are in R3, R4 and R6; `code` follows and must leave
/// its answer in R1.
fn program(code: &[[u16; 4]]) -> Vec<u8> {
    let constants = [K::Int(1), K::Int(2), K::Int(9)];
    let mut all = vec![
        op(STEP, 1, 0, 0),
        opx(CONST, 3, 0),
        opx(CONST, 4, 1),
        opx(CONST, 6, 2),
    ];
    all.extend_from_slice(code);
    all.push(op(RETURN, 1, 0, 0));
    let main = F {
        params: 0,
        registers: 16,
        code: all,
    };
    file_shapes(&SHAPES, &constants, &[main])
}

#[test]
fn variant_arity_reads_the_parsed_enums() {
    let bytes = program(&[]);
    let vm = Vm::load(&bytes).unwrap();
    assert_eq!(vm.variant_arity("Shape", 3, "Pair"), Some(2));
    assert_eq!(vm.variant_arity("Shape", 3, "Empty"), Some(0));
    // By the name the file gives the enum, and by count: another enum
    // of the same name is not this one.
    assert_eq!(vm.variant_arity("LogRegistry.Level", 1, "Info"), Some(0));
    assert_eq!(vm.variant_arity("Logger.Level", 1, "Info"), None);
    assert_eq!(vm.variant_arity("Shape", 2, "Pair"), None);
    assert_eq!(vm.variant_arity("Shape", 3, "Nope"), None);
    assert_eq!(vm.variant_arity("Nope", 3, "Pair"), None);
}

fn answer(code: &[[u16; 4]]) -> String {
    run(&program(code), None)
}

#[test]
fn values_print_and_give_their_fields_and_payloads() {
    let rows: [(&[[u16; 4]], &str); 9] = [
        (&[op(STRUCT, 1, 3, 0)], "Point(x: 1, y: 2)"),
        (&[op(STRUCT, 5, 3, 0), op(FIELD, 1, 5, 1)], "2"),
        (&[op(STRUCT, 1, 3, 3)], "HTTP.Header(name: 1)"),
        (&[op(ENUM, 1, 3, 0)], "Shape.Circle(1)"),
        (&[op(ENUM, 1, 3, 1)], "Shape.Empty"),
        (&[op(ENUM, 1, 3, 2)], "Shape.Pair(1, 2)"),
        (&[op(ENUM, 1, 3, 3)], "none"),
        (&[op(ENUM, 1, 3, 4)], "some(1)"),
        (&[op(ENUM, 1, 3, 5)], "Logger.Level.Info"),
    ];
    for (code, text) in rows {
        assert_eq!(answer(code), format!("ok {text} steps=1"), "{text}");
    }
    let rows: [(&[[u16; 4]], &str); 3] = [
        (&[op(ENUM, 5, 3, 2), op(PAYLOAD, 1, 5, 1)], "2"),
        (&[op(ENUM, 5, 3, 0), op(IS_VARIANT, 1, 5, 0)], "true"),
        (&[op(ENUM, 5, 3, 0), op(IS_VARIANT, 1, 5, 1)], "false"),
    ];
    for (code, text) in rows {
        assert_eq!(answer(code), format!("ok {text} steps=1"), "{text}");
    }
}

/// R5 is `One(a: Point(x: 1, y: 2))` and R7 `One(a: R5)`: a chain of fields
/// into one register, and two fields in a row that are no chain.
#[test]
fn a_chain_of_fields_reads_the_last_and_keeps_what_is_not_its_own() {
    let build = [
        op(STRUCT, 1, 3, 0),
        op(MOVE, 5, 1, 0),
        op(STRUCT, 5, 5, 2),
        op(STRUCT, 7, 5, 2),
    ];
    let rows: [(&[[u16; 4]], &str); 9] = [
        (&[op(FIELD, 1, 5, 0), op(FIELD, 1, 1, 1)], "ok 2 steps=1"),
        (
            &[op(FIELD, 1, 7, 0), op(FIELD, 1, 1, 0), op(FIELD, 1, 1, 1)],
            "ok 2 steps=1",
        ),
        (
            &[op(FIELD, 1, 7, 0), op(FIELD, 1, 1, 0)],
            "ok Point(x: 1, y: 2) steps=1",
        ),
        // `x = a.b; y = x.c`, and `x` is read later.
        (
            &[op(FIELD, 8, 5, 0), op(FIELD, 1, 8, 1), op(MOVE, 1, 8, 0)],
            "ok Point(x: 1, y: 2) steps=1",
        ),
        // The second reads another register than the one just written.
        (
            &[op(FIELD, 1, 7, 0), op(FIELD, 1, 5, 0)],
            "ok Point(x: 1, y: 2) steps=1",
        ),
        // A step between the two is charged.
        (
            &[op(FIELD, 1, 5, 0), op(STEP, 2, 0, 0), op(FIELD, 1, 1, 1)],
            "ok 2 steps=3",
        ),
        (&[op(FIELD, 1, 7, 0), op(FIELD, 1, 1, 1)], TAG),
        (
            &[op(FIELD, 1, 5, 0), op(FIELD, 1, 1, 1), op(FIELD, 1, 1, 0)],
            TAG,
        ),
        (&[op(FIELD, 1, 5, 1), op(FIELD, 1, 1, 0)], TAG),
    ];
    for (code, want) in rows {
        assert_eq!(answer(&[&build, code].concat()), want, "{code:?}");
    }
}

#[test]
fn an_update_changes_the_named_fields_of_a_copy() {
    let code = [
        op(STRUCT, 5, 3, 0),
        // R5 is the struct, R6 the new value of `y`
        op(STRUCT_WITH, 1, 5, 0),
    ];
    assert_eq!(answer(&code), "ok Point(x: 1, y: 9) steps=1");
    let kept = [
        op(STRUCT, 5, 3, 0),
        op(STRUCT_WITH, 7, 5, 0),
        op(MOVE, 8, 5, 0),
        op(MOVE, 9, 7, 0),
        op(LIST, 1, 8, 2),
    ];
    assert_eq!(
        answer(&kept),
        "ok [Point(x: 1, y: 2), Point(x: 1, y: 9)] steps=1"
    );
}

/// A jump table of `count` jumps from variant `first`, then the default path;
/// the answer is 10, 20 or 30 by the arm, and 99 by the default.
fn table(first: u16, count: u16, variant: u16) -> String {
    let constants = [
        K::Int(1),
        K::Int(2),
        K::Int(10),
        K::Int(20),
        K::Int(30),
        K::Int(99),
    ];
    let jumps: Vec<[u16; 4]> = [10, 12, 14]
        .iter()
        .take(usize::from(count))
        .map(|to| opx(JUMP, 0, *to))
        .collect();
    let mut code = vec![
        op(STEP, 1, 0, 0),
        opx(CONST, 3, 0),
        opx(CONST, 4, 1),
        op(ENUM, 5, 3, variant),
        op(JUMP_VARIANT, 5, first, count),
    ];
    code.extend(jumps);
    code.push(opx(CONST, 1, 5));
    code.push(opx(JUMP, 0, 15));
    code.extend([
        opx(CONST, 1, 2),
        opx(JUMP, 0, 15),
        opx(CONST, 1, 3),
        opx(JUMP, 0, 15),
        opx(CONST, 1, 4),
    ]);
    code.truncate(15);
    code.push(op(RETURN, 1, 0, 0));
    let main = F {
        params: 0,
        registers: 16,
        code,
    };
    run(&file_shapes(&SHAPES, &constants, &[main]), None)
}

#[test]
fn a_jump_table_picks_the_arm_of_the_variant_or_falls_to_the_default() {
    let rows = [
        (0, 3, 0, 10),
        (0, 3, 1, 20),
        (0, 3, 2, 30),
        (0, 3, 3, 99),
        (1, 3, 0, 99),
        (1, 3, 1, 10),
        (1, 3, 3, 30),
        (1, 3, 4, 99),
    ];
    for (first, count, variant, want) in rows {
        let line = table(first, count, variant);
        assert_eq!(
            line,
            format!("ok {want} steps=1"),
            "{first} {count} {variant}"
        );
    }
}

#[test]
fn a_field_or_a_payload_that_is_not_there_is_an_internal_error() {
    let rows: [&[[u16; 4]]; 7] = [
        &[op(STRUCT, 5, 3, 2), op(FIELD, 1, 5, 1)],
        &[op(FIELD, 1, 3, 0)],
        &[op(ENUM, 5, 3, 0), op(PAYLOAD, 1, 5, 1)],
        &[op(ENUM, 5, 3, 1), op(PAYLOAD, 1, 5, 0)],
        &[op(PAYLOAD, 1, 3, 0)],
        &[op(STRUCT, 5, 3, 0), op(IS_VARIANT, 1, 5, 0)],
        // the update of Point on an Other
        &[op(STRUCT, 5, 3, 1), op(STRUCT_WITH, 1, 5, 0)],
    ];
    for (n, code) in rows.iter().enumerate() {
        assert_eq!(answer(code), TAG, "row {n}");
    }
}

#[test]
fn a_case_with_no_arm_fails_with_the_value_in_its_message() {
    let bytes = program(&[op(ENUM, 5, 3, 0), op(NO_MATCH, 5, 0, 0)]);
    assert_eq!(
        run(&bytes, None),
        "err RUNTIME-CASE-NO-MATCH span=5 steps=1"
    );
    let mut vm = Vm::load(&bytes).unwrap();
    let mut host = FakeHost::new();
    let Status::Finished(Exit::Failed(d)) = vm.run(&mut host, 2000) else {
        panic!("the case should fail");
    };
    let json = vm.diagnostic_json(&d);
    assert!(
        json.contains("\"message\":\"no case arm matches Shape.Circle(1)\""),
        "{json}"
    );
    let plain = vm.diagnostic_text(&d);
    assert!(
        plain.contains("no case arm matches Shape.Circle(1)"),
        "{plain}"
    );
}

fn failure(constants: &[K], code: &[[u16; 4]]) -> (String, String) {
    let mut all = vec![op(STEP, 1, 0, 0)];
    all.extend_from_slice(code);
    all.push(op(RETURN, 1, 0, 0));
    let main = F {
        params: 0,
        registers: 16,
        code: all,
    };
    let bytes = file_shapes(&SHAPES, constants, &[main]);
    let mut vm = Vm::load(&bytes).unwrap();
    let mut host = FakeHost::new();
    let Status::Finished(Exit::Failed(d)) = vm.run(&mut host, 2000) else {
        panic!("the case should fail");
    };
    (
        format!("{} {:?}", d.code, d.span),
        vm.diagnostic_json(&d).into_owned(),
    )
}

#[test]
fn a_void_has_no_text_and_a_string_is_escaped_in_the_message() {
    let (line, _) = failure(&[K::Void], &[opx(CONST, 3, 0), op(NO_MATCH, 3, 0, 0)]);
    assert_eq!(line, "RUNTIME-INTERNAL Some(Span(0))");
    let (line, json) = failure(
        &[K::Str("a\"b")],
        &[opx(CONST, 3, 0), op(ENUM, 5, 3, 0), op(NO_MATCH, 5, 0, 0)],
    );
    assert_eq!(line, "RUNTIME-CASE-NO-MATCH Some(Span(3))");
    assert!(
        json.contains("\"message\":\"no case arm matches Shape.Circle(\\\"a\\\\\\\"b\\\")\""),
        "{json}"
    );
}

/// `Map.get.optional(map, key)` with the map of the constants 1 and 2 (key
/// 1 holds 2) and the key in R7, on a file whose enums are `enums`.
fn get_optional(
    enums: &'static [(&'static str, &'static [(&'static str, u32)])],
    key: i64,
) -> String {
    let shapes = Shapes {
        enums,
        builtins: &[("Map.get.optional", 2)],
        ..Shapes::default()
    };
    let constants = [K::Int(1), K::Int(2), K::Int(key)];
    let main = F {
        params: 0,
        registers: 16,
        code: vec![
            op(STEP, 1, 0, 0),
            opx(CONST, 3, 0),
            opx(CONST, 4, 1),
            op(MAP, 6, 3, 1),
            opx(CONST, 7, 2),
            op(CALL_BUILTIN, 6, 0, 0),
            op(RETURN, 6, 0, 0),
        ],
    };
    run(&file_shapes(&shapes, &constants, &[main]), None)
}

#[test]
fn an_optional_builtin_makes_the_optional_of_the_file() {
    assert_eq!(get_optional(ENUMS, 1), "ok some(2) steps=1");
    assert_eq!(get_optional(ENUMS, 9), "ok none steps=1");
    let renamed: &[(&str, &[(&str, u32)])] = &[("Maybe", &[("None", 0), ("Some", 1)])];
    assert_eq!(
        get_optional(renamed, 1),
        "err RUNTIME-INTERNAL span=5 steps=1"
    );
    let reordered: &[(&str, &[(&str, u32)])] = &[("Optional", &[("Some", 1), ("None", 0)])];
    assert_eq!(
        get_optional(reordered, 1),
        "err RUNTIME-INTERNAL span=5 steps=1"
    );
    assert_eq!(get_optional(&[], 9), "err RUNTIME-INTERNAL span=5 steps=1");
}
