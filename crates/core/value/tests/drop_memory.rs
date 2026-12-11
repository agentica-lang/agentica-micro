#![allow(clippy::unwrap_used, clippy::arithmetic_side_effects)]
//! Dropping a deep linear chain of values runs without heap allocation.

use std::rc::Rc;

use micro_testkit::Counting;
use micro_value::{List, Map, StructType, Value, VariantType};

#[global_allocator]
static COUNTING: Counting = Counting;

#[test]
fn deep_drop_runs_without_allocating() {
    let probe: Rc<str> = Rc::from("probe");
    let struct_ty = StructType::new(0, "Box", ["v"].into_iter());
    let variant_ty = VariantType::new(0, Rc::from("Wrap"), "Some", 1, false);
    let baseline = Counting::live();

    let list_chain = (0..10_000).fold(Value::nil(), |inner, _| {
        Value::list(List::from(vec![inner]))
    });
    let (extra, ()) = Counting::peak_of(|| Counting::with_limit(0, || drop(list_chain)));
    assert_eq!(extra, 0, "deep list drop allocated {extra} bytes");
    assert_eq!(Counting::live(), baseline);

    let map_chain = (0..10_000).fold(Value::string(probe.clone()), |inner, _| {
        Value::try_map(Map::try_build([(Value::int(0), inner)].into_iter()).unwrap()).unwrap()
    });
    assert_eq!(Rc::strong_count(&probe), 2);
    let (extra, ()) = Counting::peak_of(|| Counting::with_limit(0, || drop(map_chain)));
    assert_eq!(extra, 0, "deep map drop allocated {extra} bytes");
    assert_eq!(Rc::strong_count(&probe), 1);
    assert_eq!(Counting::live(), baseline);

    let struct_chain = (0..10_000).fold(Value::string(probe.clone()), |inner, _| {
        Value::try_struct(&struct_ty, [inner].into_iter()).unwrap()
    });
    assert_eq!(Rc::strong_count(&probe), 2);
    let (extra, ()) = Counting::peak_of(|| Counting::with_limit(0, || drop(struct_chain)));
    assert_eq!(extra, 0, "deep struct drop allocated {extra} bytes");
    assert_eq!(Rc::strong_count(&probe), 1);
    assert_eq!(Counting::live(), baseline);

    let enum_chain = (0..10_000).fold(Value::string(probe.clone()), |inner, _| {
        Value::try_variant(&variant_ty, [inner].into_iter()).unwrap()
    });
    assert_eq!(Rc::strong_count(&probe), 2);
    let (extra, ()) = Counting::peak_of(|| Counting::with_limit(0, || drop(enum_chain)));
    assert_eq!(extra, 0, "deep enum drop allocated {extra} bytes");
    assert_eq!(Rc::strong_count(&probe), 1);
    assert_eq!(Counting::live(), baseline);

    let mixed_chain = (0..10_000).fold(Value::string(probe.clone()), |inner, k| {
        if k % 2 == 0 {
            Value::try_function(0, [inner].into_iter()).unwrap()
        } else {
            Value::try_result(true, inner).unwrap()
        }
    });
    assert_eq!(Rc::strong_count(&probe), 2);
    let (extra, ()) = Counting::peak_of(|| Counting::with_limit(0, || drop(mixed_chain)));
    assert_eq!(extra, 0, "deep mixed drop allocated {extra} bytes");
    assert_eq!(Rc::strong_count(&probe), 1);
    assert_eq!(Counting::live(), baseline);

    let set =
        Value::try_set(Map::try_build((0..1_000).map(|i| (Value::int(i), Value::nil()))).unwrap())
            .unwrap();
    drop(set);
    assert_eq!(Counting::live(), baseline);

    let dag = (0..10_000).fold(Value::string(probe.clone()), |inner, _| {
        Value::list(List::from(vec![inner.clone(), inner]))
    });
    assert_eq!(Rc::strong_count(&probe), 3);
    drop(dag);
    assert_eq!(Rc::strong_count(&probe), 1);
    assert_eq!(Counting::live(), baseline);
}
