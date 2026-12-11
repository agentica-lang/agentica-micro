#![allow(clippy::unwrap_used, clippy::arithmetic_side_effects)]
//! Dropping a deep linear chain of values runs without heap allocation.

use std::rc::Rc;

use micro_testkit::Counting;
use micro_value::{List, Value};

#[global_allocator]
static COUNTING: Counting = Counting;

#[test]
fn deep_drop_runs_without_allocating() {
    let probe: Rc<str> = Rc::from("probe");
    let baseline = Counting::live();

    let list_chain = (0..10_000).fold(Value::nil(), |inner, _| {
        Value::list(List::from(vec![inner]))
    });
    let (extra, ()) = Counting::peak_of(|| Counting::with_limit(0, || drop(list_chain)));
    assert_eq!(extra, 0, "deep list drop allocated {extra} bytes");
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
}
