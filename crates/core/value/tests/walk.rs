#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
//! The debug form and `deep_equal` of nested lists against a recursive model
//! on random trees, and on values a hundred thousand deep on a small stack.

use std::thread;

fn list_from(items: impl IntoIterator<Item = Value>) -> List {
    let v: Vec<Value> = items.into_iter().collect();
    List::try_build(v.len(), v.into_iter()).unwrap()
}

use micro_value::{List, Value};

#[derive(Clone, PartialEq, Debug)]
enum Tree {
    Int(i64),
    Str(String),
    List(Vec<Tree>),
}

impl Tree {
    fn value(&self) -> Value {
        match self {
            Tree::Int(n) => Value::int(*n),
            Tree::Str(s) => Value::try_string(s.as_str()).unwrap(),
            Tree::List(items) => Value::try_list(
                List::try_build(items.len(), items.iter().map(Tree::value)).unwrap(),
            )
            .unwrap(),
        }
    }

    fn text(&self) -> String {
        match self {
            Tree::Int(n) => n.to_string(),
            Tree::Str(s) => format!("\"{s}\""),
            Tree::List(items) => {
                let parts: Vec<String> = items.iter().map(Tree::text).collect();
                format!("[{}]", parts.join(", "))
            }
        }
    }
}

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

fn tree(rng: &mut Rng, depth: u32) -> Tree {
    match rng.below(if depth == 0 { 2 } else { 4 }) {
        0 => Tree::Int(i64::try_from(rng.below(3)).unwrap()),
        1 => Tree::Str(["a", "", "bc"][usize::try_from(rng.below(3)).unwrap()].to_string()),
        _ => {
            let width = rng.below(7);
            Tree::List((0..width).map(|_| tree(rng, depth - 1)).collect())
        }
    }
}

/// A copy with one leaf changed, or the same tree.
fn tweak(rng: &mut Rng, t: &Tree) -> Tree {
    match t {
        Tree::Int(n) if rng.below(2) == 0 => Tree::Int(n + 1),
        Tree::List(items) if !items.is_empty() => {
            let mut items = items.clone();
            let at = usize::try_from(rng.below(items.len() as u64)).unwrap();
            items[at] = tweak(rng, &items[at]);
            if rng.below(20) == 0 {
                items.pop();
            }
            Tree::List(items)
        }
        _ => t.clone(),
    }
}

#[test]
fn text_and_equality_agree_with_a_recursive_model() {
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    let (mut equal, mut different) = (0, 0);
    for _ in 0..400 {
        let a = tree(&mut rng, 5);
        let b = tweak(&mut rng, &a);
        let (x, y) = (a.value(), b.value());
        let mut text = String::new();
        x.write_debug(&mut text).unwrap();
        assert_eq!(text, a.text());
        let answer = x.deep_equal(&y).unwrap();
        assert_eq!(answer, a == b);
        assert_eq!(y.deep_equal(&x).unwrap(), answer);
        if answer {
            equal += 1;
        } else {
            different += 1;
        }
    }
    assert!(equal > 50 && different > 50, "{equal} {different}");
}

#[test]
fn lists_of_more_than_one_leaf_compare_and_print() {
    let big = |last: i64| {
        let items: Vec<Value> = (0..2000)
            .map(Value::int)
            .chain([Value::int(last)])
            .collect();
        Value::try_list(List::try_build(items.len(), items.into_iter()).unwrap()).unwrap()
    };
    assert_eq!(big(1).deep_equal(&big(1)), Some(true));
    assert_eq!(big(1).deep_equal(&big(2)), Some(false));
    let mut text = String::new();
    big(7).write_debug(&mut text).unwrap();
    assert!(text.starts_with("[0, 1, 2, ") && text.ends_with(", 1999, 7]"));
}

fn deep(depth: usize) -> Value {
    (0..depth).fold(Value::int(0), |inner, _| {
        Value::try_list(list_from([inner])).unwrap()
    })
}

#[test]
fn a_hundred_thousand_levels_print_and_compare_on_a_small_stack() {
    thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(|| {
            let (a, b) = (deep(100_000), deep(100_000));
            assert_eq!(a.deep_equal(&b), Some(true));
            assert_eq!(a.deep_equal(&deep(99_999)), Some(false));
            let mut text = String::new();
            a.write_debug(&mut text).unwrap();
            assert_eq!(text.len(), 100_000 * 2 + 1);
            assert!(text.starts_with("[[[[") && text.contains("[0]") && text.ends_with("]]]]"));
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn a_million_deep_list_compares_and_prints_on_a_small_stack() {
    thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(|| {
            const DEPTH: usize = 1_000_000;
            let (a, b) = (deep(DEPTH), deep(DEPTH));
            assert_eq!(a.deep_equal(&b), Some(true));
            assert_eq!(a.deep_equal(&deep(DEPTH - 1)), Some(false));
            let mut text = String::new();
            a.write_debug(&mut text).unwrap();
            assert_eq!(text.len(), DEPTH * 2 + 1);
            assert!(text.starts_with("[[[[") && text.ends_with("]]]]"));
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn a_void_in_a_list_has_no_form_and_no_equality_with_a_value() {
    let with_void = Value::try_list(list_from([Value::int(1), Value::void()])).unwrap();
    assert!(with_void.write_debug(&mut String::new()).is_err());
    let same = Value::try_list(list_from([Value::int(1), Value::void()])).unwrap();
    assert_eq!(with_void.deep_equal(&same), Some(true));
    let other = Value::try_list(list_from([Value::int(1), Value::int(2)])).unwrap();
    assert_eq!(with_void.deep_equal(&other), Some(false));
}

#[test]
fn a_function_in_a_list_has_a_form_and_no_equality() {
    let f = Value::try_function(1, std::iter::empty()).unwrap();
    let list = || Value::try_list(list_from([f.clone()])).unwrap();
    let mut text = String::new();
    list().write_debug(&mut text).unwrap();
    assert_eq!(text, "[<Fn>]");
    assert_eq!(list().deep_equal(&list()), None);
    let other = Value::try_list(list_from([Value::int(1)])).unwrap();
    assert_eq!(list().deep_equal(&other), Some(false));
}

/// `x = [x, x]` repeated: a walk of every path is two to the power of `depth`.
fn shared(depth: usize, leaf: f64) -> Value {
    (0..depth).fold(Value::float(leaf), |inner, _| {
        Value::try_list(list_from([inner.clone(), inner])).unwrap()
    })
}

#[test]
fn a_chain_that_shares_each_level_is_walked_once_per_level() {
    let (a, b) = (shared(64, 1.0), shared(64, 1.0));
    assert_eq!(a.deep_equal(&a), Some(true));
    assert_eq!(a.deep_equal(&b), Some(true));
    assert_eq!(a.deep_equal(&shared(64, 2.0)), Some(false));
    assert_eq!(a.deep_equal(&shared(63, 1.0)), Some(false));
    // A NaN leaf is never equal, to another or to itself.
    let nan = shared(64, f64::NAN);
    assert_eq!(nan.deep_equal(&nan), Some(false));
}

/// The model of `Value.equal`: a NaN is never equal, not even to itself.
#[derive(Clone)]
enum Shape {
    Int(i64),
    Nan,
    List(Vec<Shape>),
}

impl Shape {
    fn value(&self) -> Value {
        match self {
            Shape::Int(n) => Value::int(*n),
            Shape::Nan => Value::float(f64::NAN),
            Shape::List(items) => {
                Value::try_list(list_from(items.iter().map(Shape::value))).unwrap()
            }
        }
    }

    fn same(&self, other: &Shape) -> bool {
        match (self, other) {
            (Shape::Int(a), Shape::Int(b)) => a == b,
            (Shape::List(a), Shape::List(b)) => {
                a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.same(y))
            }
            _ => false,
        }
    }
}

fn pair_list(items: &[&Value]) -> Value {
    Value::try_list(list_from(items.iter().map(|v| (*v).clone()))).unwrap()
}

#[test]
fn the_skip_of_a_repeated_shared_pair_does_not_change_the_answer() {
    let (x, y, z) = (ints(1), ints(2), ints(3));
    let one = Value::int(1);
    let rows = [
        (pair_list(&[&x, &x, &y]), pair_list(&[&x, &x, &z]), false),
        (pair_list(&[&x, &x, &y]), pair_list(&[&x, &x, &y]), true),
        (
            pair_list(&[&x, &one, &x]),
            pair_list(&[&x, &one, &y]),
            false,
        ),
        (pair_list(&[&x, &y, &x]), pair_list(&[&x, &y, &x]), true),
        (pair_list(&[&x, &y, &x]), pair_list(&[&x, &y, &z]), false),
    ];
    for (n, (a, b, same)) in rows.iter().enumerate() {
        assert_eq!(a.deep_equal(b), Some(*same), "row {n}");
        assert_eq!(b.deep_equal(a), Some(*same), "row {n} swapped");
    }
    // Two separate copies: the pairs differ in address but repeat in order.
    let copy = |n: i64| {
        let (s, t) = (ints(n), ints(n + 1));
        pair_list(&[&s, &Value::int(0), &s, &t, &s, &t])
    };
    assert_eq!(copy(1).deep_equal(&copy(1)), Some(true));
    assert_eq!(copy(1).deep_equal(&copy(2)), Some(false));
}

fn ints(n: i64) -> Value {
    Value::try_list(list_from([Value::int(n)])).unwrap()
}

#[test]
fn random_shared_values_agree_with_the_recursive_model() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let mut pool: Vec<(Value, Shape)> = vec![
        (Value::int(0), Shape::Int(0)),
        (Value::int(1), Shape::Int(1)),
        (Value::float(f64::NAN), Shape::Nan),
    ];
    for _ in 0..300 {
        let width = rng.below(5);
        let picks: Vec<usize> = (0..width)
            .map(|_| usize::try_from(rng.below(pool.len() as u64)).unwrap())
            .collect();
        let value = Value::try_list(list_from(picks.iter().map(|&i| pool[i].0.clone()))).unwrap();
        let shape = Shape::List(picks.iter().map(|&i| pool[i].1.clone()).collect());
        pool.push((value, shape));
    }
    let (mut yes, mut no) = (0, 0);
    for _ in 0..3000 {
        let pick = |rng: &mut Rng| usize::try_from(rng.below(pool.len() as u64)).unwrap();
        let (a, b) = (pick(&mut rng), pick(&mut rng));
        let (left, right) = (&pool[a], &pool[b]);
        let want = left.1.same(&right.1);
        assert_eq!(left.0.deep_equal(&right.0), Some(want), "{a} {b}");
        // The same shape built again, with nothing shared.
        assert_eq!(
            left.0.deep_equal(&left.1.value()),
            Some(left.1.same(&left.1))
        );
        if want {
            yes += 1;
        } else {
            no += 1;
        }
    }
    assert!(yes > 100 && no > 100, "{yes} {no}");
}

/// A range is a scalar: it prints with its kind inside a list, and it equals
/// another by both ends and the kind (`vm/equal.c`).
#[test]
fn a_range_in_a_list_prints_and_compares_by_ends_and_kind() {
    let list = |r: &[Value]| Value::try_list(list_from(r.iter().cloned())).unwrap();
    let (a, b, c) = (
        Value::range(1, 3, false),
        Value::range(1, 3, true),
        Value::range(1, 4, true),
    );
    let mut text = String::new();
    list(&[a.clone(), b.clone(), Value::int(1)])
        .write_debug(&mut text)
        .unwrap();
    assert_eq!(text, "[1..3, 1...3, 1]");
    let rows = [
        (&a, &Value::range(1, 3, false), true),
        (&a, &b, false),
        (&b, &c, false),
        (&a, &Value::range(2, 3, false), false),
        (&a, &Value::int(1), false),
    ];
    for (x, y, expected) in rows {
        assert_eq!(x.deep_equal(y), Some(expected));
        assert_eq!(
            list(std::slice::from_ref(x)).deep_equal(&list(std::slice::from_ref(y))),
            Some(expected)
        );
        assert_eq!(x.same(y), Some(expected));
    }
}
