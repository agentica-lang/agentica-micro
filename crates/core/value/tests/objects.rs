#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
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

use micro_value::{List, ObjectError, StructType, Value, VariantType};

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

fn variant(index: u32, name: &str, arity: usize, optional: bool) -> Rc<VariantType> {
    let owner = if optional { "Optional" } else { "Shape" };
    VariantType::new(index, Rc::from(owner), name, arity, optional)
}

fn built(ty: &Rc<VariantType>, payload: Vec<Value>) -> Value {
    Value::try_variant(ty, payload.into_iter()).unwrap()
}

#[test]
fn structs_and_enums_print_as_the_c_vm_does() {
    let p = make(
        &point(0),
        vec![Value::int(1), Value::try_string("a").unwrap()],
    );
    assert_eq!(debug(&p), "Point(x: 1, y: \"a\")");
    let unit = make(&StructType::new(1, "Unit", [].into_iter()), vec![]);
    assert_eq!(debug(&unit), "Unit()");
    let circle = variant(0, "Circle", 1, false);
    let empty = variant(1, "Empty", 0, false);
    assert_eq!(
        debug(&built(&circle, vec![Value::float(2.5)])),
        "Shape.Circle(2.5)"
    );
    assert_eq!(debug(&built(&empty, vec![])), "Shape.Empty");
    let quiet = variant(4, "Quiet", 1, false);
    assert_eq!(debug(&built(&quiet, vec![Value::void()])), "Shape.Quiet()");
    let none = variant(2, "None", 0, true);
    let some = variant(3, "Some", 1, true);
    assert_eq!(debug(&built(&none, vec![])), "none");
    assert_eq!(debug(&built(&some, vec![Value::int(3)])), "some(3)");
    let nested_items = [
        p.clone(),
        built(&some, vec![built(&circle, vec![p])]),
        built(&none, vec![]),
    ];
    let nested =
        Value::try_list(List::try_build(nested_items.len(), nested_items.into_iter()).unwrap())
            .unwrap();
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
    let circle = variant(0, "Circle", 1, false);
    let square = variant(1, "Square", 1, false);
    let (x, y) = (
        built(&circle, vec![a.clone()]),
        built(&circle, vec![b.clone()]),
    );
    assert_eq!(x.deep_equal(&y), Some(true));
    assert_eq!(x.deep_equal(&built(&circle, vec![c])), Some(false));
    assert_eq!(x.deep_equal(&built(&square, vec![a.clone()])), Some(false));
    assert_eq!(x.deep_equal(&a), Some(false));
    let nullary = variant(2, "Other", 0, false);
    let (n, m) = (built(&nullary, vec![]), built(&nullary, vec![]));
    assert_eq!(n.deep_equal(&m), Some(true));
    assert_eq!(
        n.deep_equal(&built(&variant(3, "Else", 0, false), vec![])),
        Some(false)
    );
    assert_eq!(a.equal(&b), None);
    assert_eq!(a.same(&Value::int(1)), Some(false));
    assert_eq!(a.same(&b), None);
}

#[test]
fn an_update_copies_one_struct_and_leaves_the_old_one() {
    let ty = point(0);
    let a = make(&ty, vec![Value::int(1), Value::int(2)]);
    let b = a.try_with(&ty, [(1, Value::int(9))].into_iter()).unwrap();
    assert_eq!(debug(&a), "Point(x: 1, y: 2)");
    assert_eq!(debug(&b), "Point(x: 1, y: 9)");
    let wrong = |value: &Value, ty: &StructType, at: usize| {
        value.try_with(ty, [(at, Value::nil())].into_iter()).err()
    };
    assert_eq!(wrong(&a, &ty, 2), Some(ObjectError::Shape));
    assert_eq!(wrong(&a, &point(1), 0), Some(ObjectError::Shape));
    let three = StructType::new(0, "Point", ["x", "y", "z"].into_iter());
    assert_eq!(wrong(&a, &three, 0), Some(ObjectError::Shape));
    assert_eq!(wrong(&Value::int(1), &ty, 0), Some(ObjectError::Shape));
}

#[test]
fn a_count_that_is_not_the_types_is_refused() {
    let ty = point(0);
    let few = Value::try_struct(&ty, [Value::int(1)].into_iter()).err();
    let many = Value::try_struct(&ty, (1..=3).map(Value::int)).err();
    assert_eq!(
        (few, many),
        (Some(ObjectError::Shape), Some(ObjectError::Shape))
    );
    let circle = variant(0, "Circle", 1, false);
    let refused = |items: Vec<Value>| Value::try_variant(&circle, items.into_iter()).err();
    assert_eq!(refused(vec![]), Some(ObjectError::Shape));
    assert_eq!(refused(vec![Value::nil(); 2]), Some(ObjectError::Shape));
}

/// A chain of `depth` levels, each a struct or an enum value holding the one
/// below, with `leaf` at the bottom.
fn chain(depth: usize, leaf: Value) -> Value {
    let ty = StructType::new(0, "Cell", ["next"].into_iter());
    let more = variant(0, "More", 1, false);
    (0..depth).fold(leaf, |inner, k| {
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
            let probe = StructType::new(0, "Probe", core::iter::empty());
            let (a, b) = (
                chain(DEPTH, Value::int(0)),
                chain(
                    DEPTH,
                    Value::try_struct(&probe, core::iter::empty()).unwrap(),
                ),
            );
            let other = chain(DEPTH, Value::int(1));
            assert_eq!(a.deep_equal(&other), Some(false));
            assert_eq!(a.deep_equal(&a.clone()), Some(true));
            let text = debug(&a);
            assert!(text.starts_with("Shape.More(Cell(next: Shape.More("));
            assert!(text.ends_with(&format!("0{}", ")".repeat(DEPTH))));
            assert_eq!(text.matches('(').count(), DEPTH);
            drop((a, other));
            assert_eq!(Rc::strong_count(&probe), 2);
            drop(b);
            assert_eq!(Rc::strong_count(&probe), 1);
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn a_nan_field_is_not_equal_to_itself() {
    let a = make(&point(0), vec![Value::float(f64::NAN), Value::int(1)]);
    assert_eq!(a.deep_equal(&a.clone()), Some(false));
}

#[test]
fn a_struct_held_twice_at_every_level_compares_in_linear_time() {
    let ty = point(0);
    let top = (0..64).fold(Value::int(0), |inner, _| {
        make(&ty, vec![inner.clone(), inner])
    });
    assert_eq!(top.deep_equal(&top.clone()), Some(true));
}
