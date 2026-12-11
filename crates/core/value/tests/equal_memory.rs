#![allow(clippy::unwrap_used, clippy::arithmetic_side_effects)]
//! `Value::deep_equal` of wide lists whose items are held elsewhere too must
//! not allocate in proportion to the list: its work stack grows with the
//! depth only.

use micro_testkit::Counting;
use micro_value::Value;

#[global_allocator]
static COUNTING: Counting = Counting;

/// `n` one-item lists, each also kept in `keep`, in one list.
fn wide(n: i64, keep: &mut Vec<Value>) -> Value {
    let items: Vec<Value> = (0..n)
        .map(|i| Value::list([Value::int(i)].into_iter().collect()))
        .collect();
    keep.extend(items.iter().cloned());
    Value::list(items.into_iter().collect())
}

#[test]
fn equal_of_wide_shared_lists_allocates_only_for_its_depth() {
    let mut keep = Vec::new();
    let (a, b) = (wide(10_000, &mut keep), wide(10_000, &mut keep));
    let (extra, equal) = Counting::peak_of(|| a.deep_equal(&b));
    assert_eq!(equal, Some(true));
    // The frames take 1,152 bytes (a frame of maps is the larger, 270); a
    // table of the pairs would take about 40 each, 400 KB for these lists.
    assert!(extra < 2048, "{extra} bytes");
    assert_eq!(keep.len(), 20_000);
}
