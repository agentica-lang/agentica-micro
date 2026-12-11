#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(clippy::unwrap_used, clippy::arithmetic_side_effects)]
//! The memory of structs: a struct is asked of the heap first (an `Err`, not an
//! abort, and nothing kept), an update copies the fields of that one struct
//! and nothing below them, and a nullary variant that is cloned allocates
//! nothing.

use std::rc::Rc;

use micro_testkit::Counting;
use micro_value::{ObjectError, StructType, Value, VariantType};

#[global_allocator]
static COUNTING: Counting = Counting;

struct Nothing;

impl std::fmt::Write for Nothing {
    fn write_str(&mut self, _: &str) -> std::fmt::Result {
        Ok(())
    }
}

const FIELDS: usize = 4_000;

fn peak_of<T>(f: impl FnOnce() -> T) -> (usize, T) {
    Counting::peak_of(f)
}

#[test]
fn a_struct_is_asked_for_and_an_update_copies_its_fields_once() {
    let names: Vec<String> = (0..FIELDS).map(|k| format!("f{k}")).collect();
    let ty: Rc<StructType> = StructType::new(0, "Wide", names.iter().map(String::as_str));
    let held = Value::try_list(
        micro_value::List::try_build(8, core::iter::repeat_n(Value::int(1), 8)).unwrap(),
    )
    .unwrap();
    let asked = FIELDS * std::mem::size_of::<Value>();

    let (extra, wide) =
        peak_of(|| Value::try_struct(&ty, (0..FIELDS).map(|_| held.clone())).unwrap());
    assert!(extra >= asked && extra <= asked + 128, "{extra} of {asked}");

    let (extra, updated) = peak_of(|| {
        wide.try_with(&ty, [(7, Value::int(0))].into_iter())
            .unwrap()
    });
    assert!(extra >= asked && extra <= asked + 128, "{extra} of {asked}");
    drop(updated);

    let before = Counting::live();
    let (refused, made) = Counting::with_limit(asked / 2, || {
        (
            wide.try_with(&ty, [].into_iter()).err(),
            Value::try_struct(&ty, (0..FIELDS).map(|_| held.clone())).err(),
        )
    });
    assert_eq!(refused, Some(ObjectError::Heap));
    assert_eq!(made, Some(ObjectError::Heap));
    assert_eq!(Counting::live(), before);

    // the order of a map that is printed is asked of the heap
    let mut map = micro_value::Map::new();
    for n in 0..1_000 {
        map = map.try_put(Value::int(n), Value::nil()).unwrap();
    }
    let map = Value::try_map(map).unwrap();
    let refused = Counting::with_limit(100, || map.try_debug(&mut Nothing));
    assert_eq!(refused, Err(micro_value::DebugError::Heap));
    assert_eq!(map.try_debug(&mut Nothing), Ok(()));

    let nullary = VariantType::new(0, Rc::from("Color"), "Red", 0, false);
    let red = Value::try_variant(&nullary, [].into_iter()).unwrap();
    let (extra, ()) = peak_of(|| {
        for _ in 0..1_000 {
            std::hint::black_box(red.clone());
        }
    });
    assert_eq!(extra, 0);
}
