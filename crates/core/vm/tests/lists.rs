#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(clippy::unwrap_used, clippy::panic, clippy::arithmetic_side_effects)]
//! `LIST`, `LIST_LEN`, `LIST_GET`, the text of lists and `Value.equal`, on
//! whole files built by `common`. The expected texts and answers are what the
//! C VM prints for the same values.

mod common;

use common::*;

/// A value to build into registers with `CONST` and `LIST`.
enum T {
    Int(i64),
    Float(f64),
    Str(&'static str),
    Void,
    List(Vec<T>),
}

fn i(n: i64) -> T {
    T::Int(n)
}

fn s(text: &'static str) -> T {
    T::Str(text)
}

fn l(items: Vec<T>) -> T {
    T::List(items)
}

fn ints(items: &[i64]) -> T {
    l(items.iter().map(|&n| i(n)).collect())
}

struct Build {
    constants: Vec<K>,
    code: Vec<[u16; 4]>,
    registers: u16,
}

impl Build {
    fn new() -> Self {
        Self {
            constants: vec![],
            code: vec![op(STEP, 1, 0, 0)],
            registers: 2,
        }
    }

    fn constant(&mut self, k: K, dst: u16) {
        let at = u32::try_from(self.constants.len()).unwrap();
        self.constants.push(k);
        self.code.push(opx(CONST, dst, at));
    }

    /// Builds `t` into `dst`; the registers above it are scratch.
    fn emit(&mut self, t: &T, dst: u16) {
        self.registers = self.registers.max(dst + 2);
        match t {
            T::Int(n) => self.constant(K::Int(*n), dst),
            T::Float(x) => self.constant(K::Float(*x), dst),
            T::Str(text) => self.constant(K::Str(text), dst),
            T::Void => self.constant(K::Void, dst),
            T::List(items) => {
                for (k, item) in items.iter().enumerate() {
                    self.emit(item, dst + 1 + u16::try_from(k).unwrap());
                }
                let n = u16::try_from(items.len()).unwrap();
                self.code.push(op(LIST, dst, dst + 1, n));
            }
        }
    }

    /// Returns R1 and ends.
    fn finish(mut self, builtins: &[(&str, u32)]) -> Vec<u8> {
        self.code.push(op(RETURN, 1, 0, 0));
        let main = F {
            params: 0,
            registers: u32::from(self.registers),
            code: self.code,
        };
        file_with(builtins, &self.constants, 0, &[main], 0)
    }
}

/// The outcome of a program that returns `t`.
fn value(t: &T) -> String {
    let mut b = Build::new();
    b.emit(t, 1);
    run(&b.finish(&[]), None)
}

/// `Value.equal(a, b)`.
fn equal(a: &T, b: &T) -> String {
    let mut build = Build::new();
    build.emit(a, 1);
    build.emit(b, 2);
    build.code.push(opx(CALL_BUILTIN, 1, 0));
    run(&build.finish(&[("Value.equal", 2)]), None)
}

/// `opcode R1 R1 R2` on `a` and `b`.
fn binary(opcode: u16, a: &T, b: &T) -> String {
    let mut build = Build::new();
    build.emit(a, 1);
    build.emit(b, 2);
    build.code.push(op(opcode, 1, 1, 2));
    run(&build.finish(&[]), None)
}

const TAG: &str = "err RUNTIME-INTERNAL span=0 steps=1";

#[test]
fn lists_print_as_the_c_vm_prints_them() {
    let rows = [
        (l(vec![]), "[]"),
        (ints(&[1, -2]), "[1, -2]"),
        (
            l(vec![ints(&[1, 2]), l(vec![]), ints(&[3])]),
            "[[1, 2], [], [3]]",
        ),
        (
            l(vec![l(vec![ints(&[1])]), l(vec![ints(&[2, 3]), l(vec![])])]),
            "[[[1]], [[2, 3], []]]",
        ),
        (l(vec![l(vec![]), l(vec![])]), "[[], []]"),
        (
            l(vec![
                s("a\"b"),
                s("tab\t"),
                s("nl\n"),
                s("\u{e9} \u{3bb}"),
                s(""),
                s("\\"),
                s("cr\r"),
            ]),
            "[\"a\\\"b\", \"tab\\t\", \"nl\\n\", \"\u{e9} \u{3bb}\", \"\", \"\\\\\", \"cr\\r\"]",
        ),
        (
            l(vec![
                T::Float(1.5),
                T::Float(-0.0),
                T::Float(2.0),
                T::Float(1e8),
                T::Float(1e22),
                T::Float(0.1),
            ]),
            "[1.5, -0.0, 2.0, 100000000.0, 1e+22, 0.1]",
        ),
    ];
    for (t, text) in rows {
        assert_eq!(value(&t), format!("ok {text} steps=1"), "{text}");
    }
}

#[test]
fn a_void_in_a_list_has_no_text() {
    let mut b = Build::new();
    b.emit(&l(vec![i(1), T::Void]), 1);
    b.code.push(op(INSPECT, 1, 1, 0));
    assert_eq!(run(&b.finish(&[]), None), TAG);
}

/// `[10, 20, 30][index]`: the span of `LIST_GET` is its index, 6.
fn get(index: i64) -> String {
    let code = vec![
        op(STEP, 1, 0, 0),
        opx(CONST, 1, 0),
        opx(CONST, 2, 1),
        opx(CONST, 3, 2),
        op(LIST, 0, 1, 3),
        opx(CONST, 4, 3),
        op(LIST_GET, 0, 0, 4),
        op(RETURN, 0, 0, 0),
    ];
    let main = F {
        params: 0,
        registers: 5,
        code,
    };
    let constants = [K::Int(10), K::Int(20), K::Int(30), K::Int(index)];
    run(&file(&constants, 0, &[main], 0), None)
}

#[test]
fn list_get_checks_the_index_against_the_length() {
    let out = "err RUNTIME-INDEX-OUT-OF-RANGE span=6 steps=1";
    let rows = [
        (0, "ok 10 steps=1"),
        (2, "ok 30 steps=1"),
        (3, out),
        (-1, out),
        (i64::MIN, out),
        (i64::MAX, out),
    ];
    for (index, expected) in rows {
        assert_eq!(get(index), expected, "index {index}");
    }
}

#[test]
fn list_len_and_the_wrong_tags() {
    let len = |t: &T| {
        let mut b = Build::new();
        b.emit(t, 2);
        b.code.push(op(LIST_LEN, 1, 2, 0));
        run(&b.finish(&[]), None)
    };
    assert_eq!(len(&l(vec![])), "ok 0 steps=1");
    assert_eq!(len(&ints(&[5, 6, 7])), "ok 3 steps=1");
    assert_eq!(len(&l(vec![ints(&[1, 2])])), "ok 1 steps=1");
    assert_eq!(len(&i(3)), TAG);
    let index = |list: &T, at: &T| {
        let mut b = Build::new();
        b.emit(list, 2);
        b.emit(at, 3);
        b.code.push(op(LIST_GET, 1, 2, 3));
        run(&b.finish(&[]), None)
    };
    assert_eq!(index(&ints(&[1]), &s("0")), TAG);
    assert_eq!(index(&i(1), &i(0)), TAG);
    assert_eq!(index(&ints(&[1]), &T::Float(0.0)), TAG);
}

#[test]
fn value_equal_compares_lists_by_content() {
    let rows = [
        (ints(&[1, 2]), ints(&[1, 2]), true),
        (ints(&[1, 2]), ints(&[1, 3]), false),
        (ints(&[1, 2]), ints(&[1, 2, 3]), false),
        (ints(&[1, 2, 3]), ints(&[1, 2]), false),
        (l(vec![]), l(vec![]), true),
        (l(vec![]), ints(&[0]), false),
        (l(vec![l(vec![]), l(vec![])]), l(vec![l(vec![])]), false),
        (
            l(vec![ints(&[1]), ints(&[2, 3])]),
            l(vec![ints(&[1]), ints(&[2, 3])]),
            true,
        ),
        (
            l(vec![ints(&[1]), ints(&[2, 3])]),
            l(vec![ints(&[1]), ints(&[2, 4])]),
            false,
        ),
        (
            l(vec![ints(&[1]), ints(&[2, 3])]),
            l(vec![ints(&[1]), ints(&[2])]),
            false,
        ),
        (l(vec![s("a"), s("b")]), l(vec![s("a"), s("b")]), true),
        (l(vec![s("a"), s("b")]), l(vec![s("a"), s("c")]), false),
        (l(vec![T::Float(0.0)]), l(vec![T::Float(-0.0)]), true),
        (
            l(vec![T::Float(f64::NAN)]),
            l(vec![T::Float(f64::NAN)]),
            false,
        ),
        (ints(&[1]), l(vec![T::Float(1.0)]), false),
        (ints(&[1]), i(1), false),
        (i(1), ints(&[1]), false),
        (s("a"), s("a"), true),
    ];
    for (n, (a, b, same)) in rows.iter().enumerate() {
        assert_eq!(equal(a, b), format!("ok {same} steps=1"), "row {n}");
    }
}

#[test]
fn value_equal_of_one_list_with_itself_still_walks() {
    // The same list in both slots: equal, unless an item is a NaN.
    let twice = |t: &T| {
        let mut b = Build::new();
        b.emit(t, 1);
        b.code.push(op(MOVE, 2, 1, 0));
        b.code.push(opx(CALL_BUILTIN, 1, 0));
        run(&b.finish(&[("Value.equal", 2)]), None)
    };
    assert_eq!(
        twice(&l(vec![ints(&[1]), l(vec![s("x")])])),
        "ok true steps=1"
    );
    assert_eq!(twice(&l(vec![T::Float(f64::NAN)])), "ok false steps=1");
}

#[test]
fn eq_ne_and_same_do_not_take_lists() {
    // `==` on lists is `Value.equal`: the opcodes refuse a pair of lists, as
    // the C VM does, and SAME of two kinds is false.
    for opcode in [EQ, NE, SAME] {
        assert_eq!(binary(opcode, &ints(&[1]), &ints(&[1])), TAG, "op {opcode}");
    }
    assert_eq!(binary(SAME, &ints(&[1]), &i(1)), "ok false steps=1");
    assert_eq!(binary(EQ, &ints(&[1]), &i(1)), TAG);
}

#[test]
fn a_list_window_past_the_frame_is_refused_at_load() {
    // LIST R1 = R1..R5 in a frame of 3 registers.
    let code = vec![op(STEP, 1, 0, 0), op(LIST, 1, 1, 5), op(RETURN, 1, 0, 0)];
    let main = F {
        params: 0,
        registers: 3,
        code,
    };
    let bytes = file(&[], 0, &[main], 0);
    let code = micro_vm::Vm::load(&bytes).err().map(|e| e.code());
    assert_eq!(code, Some(micro_vm::Code::LoadInstruction));
}

/// `x = [x, x]` a hundred times, then `Value.equal(x, x)`: a walk of every
/// path would take 2^100 steps.
#[test]
fn value_equal_of_a_shared_chain_is_linear() {
    let code = vec![
        op(STEP, 1, 0, 0),
        opx(CONST, 1, 0),
        opx(CONST, 3, 1),
        opx(CONST, 4, 2),
        opx(CONST, 5, 0),
        op(STEP, 1, 0, 0),
        op(LT_I, 6, 3, 4),
        opx(JUMP_IF_FALSE, 6, 12),
        op(MOVE, 2, 1, 0),
        op(LIST, 1, 1, 2),
        op(ADD_I, 3, 3, 5),
        opx(JUMP, 0, 5),
        op(MOVE, 2, 1, 0),
        opx(CALL_BUILTIN, 1, 0),
        op(RETURN, 1, 0, 0),
    ];
    let main = F {
        params: 0,
        registers: 7,
        code,
    };
    let constants = [K::Int(1), K::Int(0), K::Int(100)];
    let bytes = file_with(&[("Value.equal", 2)], &constants, 0, &[main], 0);
    assert_eq!(run(&bytes, None), "ok true steps=102");
}
