#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(clippy::unwrap_used, clippy::arithmetic_side_effects)]
//! The memory of a function value of 10,000 captures: the captures are
//! reserved once and exactly, before they are taken, and a heap that cannot
//! hold them is an `Err`, not an abort.

use micro_testkit::Counting;
use micro_value::Value;

#[global_allocator]
static COUNTING: Counting = Counting;

const N: usize = 10_000;

#[test]
fn the_captures_are_reserved_once_and_a_full_heap_is_an_error() {
    let captures = vec![Value::int(7); N];
    let asked = N * std::mem::size_of::<Value>();

    let (extra, f) =
        Counting::peak_of(|| Value::try_function(3, captures.iter().cloned()).unwrap());
    let node_overhead = 64 + std::mem::size_of::<Value>();
    assert!(
        extra >= asked && extra <= asked + node_overhead,
        "{extra} of {asked}"
    );
    let (function, held) = f.as_function().unwrap();
    assert_eq!((function, held.len()), (3, N));
    drop(f);

    assert!(
        Counting::with_limit(asked / 2, || Value::try_function(
            3,
            captures.iter().cloned()
        ))
        .is_err()
    );
}
