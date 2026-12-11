#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(
    clippy::unwrap_used,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_wrap
)]
//! The memory of `List::push`: `n` and `2n` pushes with each intermediate list
//! kept (so every push shares rather than mutating in place) allocate under
//! 2.5 times as much for `2n` as for `n`.

use micro_testkit::Counting;
use micro_value::{List, Value};

#[global_allocator]
static COUNTING: Counting = Counting;

fn push_bytes(n: usize) -> usize {
    let mut kept = Vec::with_capacity(n);
    let before = Counting::live();
    let mut list = List::new();
    for i in 0..n {
        list = list.try_push(Value::int(i as i64)).unwrap();
        kept.push(list.clone());
    }
    let used = Counting::live() - before;
    drop(kept);
    drop(list);
    used
}

#[test]
fn doubled_list_pushes_stay_under_two_and_a_half_times() {
    let n = 10_000;
    let one = push_bytes(n);
    let two = push_bytes(2 * n);
    assert!(
        two * 10 < one * 25,
        "2n pushes ({two}) >= 2.5 * n pushes ({one})"
    );
}
