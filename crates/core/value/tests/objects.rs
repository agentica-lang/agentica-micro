#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
//! Struct and enum values: their text as the C VM prints it (`vm/text.c`),
//! `Value.equal`, the update that copies one struct, and values two hundred
//! thousand deep (drop, compare, print) on a small stack.

use std::rc::Rc;
use std::thread;

use micro_value::{List, StructType, UpdateError, Value, VariantType};

fn debug(v: &Value) -> String {
    let mut out = String::new();
    v.write_debug(&mut out).unwrap();
    out
}

fn point(index: u32) -> Rc<StructType> {
    StructType::new(index, "Point", ["x", "y"].into_iter())
}

fn make(ty: &Rc<StructType>, fields: Vec<Value>) -> Value {
    Value::try_struct(ty, fields.into_iter()).unwrap()
}

fn variant(index: u32, name: &str, optional: bool) -> Rc<VariantType> {
    let owner = if optional { "Optional" } else { "Shape" };
    VariantType::new(index, Rc::from(owner), name, optional)
}

fn built(ty: &Rc<VariantType>, payload: Vec<Value>) -> Value {
    Value::try_variant(ty, payload.into_iter()).unwrap()
}

#[test]
fn structs_and_enums_print_as_the_c_vm_does() {
    let p = make(&point(0), vec![Value::int(1), Value::string("a")]);
    assert_eq!(debug(&p), "Point(x: 1, y: \"a\")");
    let unit = make(&StructType::new(1, "Unit", [].into_iter()), vec![]);
    assert_eq!(debug(&unit), "Unit()");
    let circle = variant(0, "Circle", false);
    let empty = variant(1, "Empty", false);
    assert_eq!(
        debug(&built(&circle, vec![Value::float(2.5)])),
        "Shape.Circle(2.5)"
    );
    assert_eq!(debug(&built(&empty, vec![])), "Shape.Empty");
    assert_eq!(debug(&built(&empty, vec![Value::void()])), "Shape.Empty()");
    let none = variant(2, "None", true);
    let some = variant(3, "Some", true);
    assert_eq!(debug(&built(&none, vec![])), "none");
    assert_eq!(debug(&built(&some, vec![Value::int(3)])), "some(3)");
    let nested = Value::list(List::from(vec![
        p.clone(),
        built(&some, vec![built(&circle, vec![p])]),
        built(&none, vec![]),
    ]));
    assert_eq!(
        debug(&nested),
        "[Point(x: 1, y: \"a\"), some(Shape.Circle(Point(x: 1, y: \"a\"))), none]"
    );
}

#[test]
fn equal_means_one_type_and_equal_items() {
    let ty = point(0);
    let a = make(&ty, vec![Value::int(1), Value::int(2)]);
    let b = make(&ty, vec![Value::int(1), Value::int(2)]);
    let c = make(&ty, vec![Value::int(1), Value::int(3)]);
    let other = make(&point(1), vec![Value::int(1), Value::int(2)]);
    assert_eq!(a.deep_equal(&b), Some(true));
    assert_eq!(a.deep_equal(&c), Some(false));
    assert_eq!(a.deep_equal(&other), Some(false));
    let circle = variant(0, "Circle", false);
    let square = variant(1, "Square", false);
    let (x, y) = (
        built(&circle, vec![a.clone()]),
        built(&circle, vec![b.clone()]),
    );
    assert_eq!(x.deep_equal(&y), Some(true));
    assert_eq!(x.deep_equal(&built(&circle, vec![c])), Some(false));
    assert_eq!(x.deep_equal(&built(&square, vec![a.clone()])), Some(false));
    assert_eq!(x.deep_equal(&a), Some(false));
    let (n, m) = (built(&square, vec![]), built(&square, vec![]));
    assert_eq!(n.deep_equal(&m), Some(true));
    assert_eq!(n.deep_equal(&built(&circle, vec![])), Some(false));
    assert_eq!(a.equal(&b), None);
    assert_eq!(a.same(&Value::int(1)), Some(false));
    assert_eq!(a.same(&b), None);
}

#[test]
fn an_update_copies_one_struct_and_leaves_the_old_one() {
    let ty = point(0);
    let a = make(&ty, vec![Value::int(1), Value::int(2)]);
    let b = a.try_with([(1, Value::int(9))].into_iter()).unwrap();
    assert_eq!(debug(&a), "Point(x: 1, y: 2)");
    assert_eq!(debug(&b), "Point(x: 1, y: 9)");
    assert_eq!(b.as_struct().map(|(t, _)| t.index()), Some(0));
    assert_eq!(
        a.try_with([(2, Value::nil())].into_iter()).err(),
        Some(UpdateError::Wrong)
    );
    assert_eq!(
        Value::int(1).try_with([].into_iter()).err(),
        Some(UpdateError::Wrong)
    );
}

/// A chain of `depth` levels, each a struct or an enum value holding the one
/// below, built the same way every time.
fn chain(depth: usize) -> Value {
    let ty = StructType::new(0, "Cell", ["next"].into_iter());
    let more = variant(0, "More", false);
    (0..depth).fold(Value::int(0), |inner, k| {
        if k % 2 == 0 {
            make(&ty, vec![inner])
        } else {
            built(&more, vec![inner])
        }
    })
}

#[test]
fn a_chain_two_hundred_thousand_deep_drops_compares_and_prints_flat() {
    thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(|| {
            const DEPTH: usize = 200_000;
            let (a, b) = (chain(DEPTH), chain(DEPTH));
            assert_eq!(a.deep_equal(&b), Some(true));
            let other = chain(DEPTH + 1);
            assert_eq!(a.deep_equal(&other), Some(false));
            let text = debug(&a);
            assert!(text.starts_with("Shape.More(Cell(next: Shape.More("));
            assert!(text.ends_with(&format!("0{}", ")".repeat(DEPTH))));
            assert_eq!(text.matches('(').count(), DEPTH);
            drop((a, b, other));
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn a_struct_held_twice_at_every_level_compares_in_linear_time() {
    let ty = point(0);
    let top = (0..64).fold(Value::int(0), |inner, _| {
        make(&ty, vec![inner.clone(), inner])
    });
    assert_eq!(top.deep_equal(&top.clone()), Some(true));
}
