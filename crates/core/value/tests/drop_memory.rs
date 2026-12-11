#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(clippy::unwrap_used, clippy::arithmetic_side_effects)]

use std::rc::Rc;

use micro_testkit::Counting;
use micro_value::{List, Map, StructType, Value, VariantType};

#[global_allocator]
static COUNTING: Counting = Counting;

fn list<const N: usize>(children: [Value; N]) -> Value {
    Value::try_list(List::try_build(N, children.into_iter()).unwrap()).unwrap()
}

fn deep(wrap: impl Fn(Value) -> Value) -> Value {
    (0..10_000).fold(Value::try_string("probe").unwrap(), |inner, _| wrap(inner))
}

#[test]
fn drop_reclaims_values_without_allocation() {
    let struct_ty = StructType::new(0, "Box", ["v"].into_iter());
    let variant_ty = VariantType::new(0, Rc::from("Wrap"), "Some", 1, false);
    let list_row = || deep(|inner| list([inner]));
    let map_row = || {
        deep(|inner| {
            Value::try_map(Map::try_build([(Value::int(0), inner)].into_iter()).unwrap()).unwrap()
        })
    };
    let set_row = || {
        deep(|inner| {
            Value::try_set(Map::try_build([(Value::int(0), inner)].into_iter()).unwrap()).unwrap()
        })
    };
    let struct_row = || deep(|inner| Value::try_struct(&struct_ty, [inner].into_iter()).unwrap());
    let variant_row =
        || deep(|inner| Value::try_variant(&variant_ty, [inner].into_iter()).unwrap());
    let closure_row = || deep(|inner| Value::try_function(0, [inner].into_iter()).unwrap());
    let result_row = || deep(|inner| Value::try_result(true, inner).unwrap());
    let shared_row = || deep(|inner| list([inner.clone(), inner]));
    let distinct_row = || list([list([Value::int(1)]), list([Value::int(2)])]);
    let wide_row = || {
        Value::try_map(
            Map::try_build((0..96).map(|key| {
                (
                    Value::int(key),
                    (0..256).fold(Value::int(key), |inner, _| list([inner])),
                )
            }))
            .unwrap(),
        )
        .unwrap()
    };
    let rows: [(&str, &dyn Fn() -> Value); 10] = [
        ("distinct lists", &distinct_row),
        ("wide map", &wide_row),
        ("list", &list_row),
        ("map", &map_row),
        ("set", &set_row),
        ("struct", &struct_row),
        ("variant", &variant_row),
        ("closure", &closure_row),
        ("result", &result_row),
        ("shared list", &shared_row),
    ];
    for (name, make) in rows {
        let baseline = Counting::live();
        let value = make();
        let requests = Counting::attempts();
        Counting::with_limit(0, || drop(value));
        assert_eq!(Counting::attempts(), requests, "{name} requested memory");
        assert_eq!(Counting::live(), baseline, "{name} retained memory");
    }
}
