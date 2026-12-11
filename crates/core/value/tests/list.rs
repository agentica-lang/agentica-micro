#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
//! The persistent list against a `Vec` model: the trie boundaries, old
//! versions staying as they were, and random operations from a fixed seed.

use std::thread;

use micro_value::{List, Value};

fn ints(items: &[i64]) -> List {
    List::try_build(items.len(), items.iter().map(|&n| Value::int(n))).unwrap()
}

fn contents(list: &List) -> Vec<i64> {
    list.iter().map(|v| v.as_int().unwrap()).collect()
}

fn pushed(items: &[i64]) -> List {
    items.iter().fold(List::new(), |list, &n| {
        list.try_push(Value::int(n)).unwrap()
    })
}

fn same(list: &List, model: &[i64]) {
    assert_eq!(list.len(), model.len());
    assert_eq!(contents(list), model);
    assert_eq!(list.iter().len(), model.len());
    if model.len() > 40 {
        let mut it = list.iter();
        it.nth(39);
        assert_eq!(it.len(), model.len() - 40);
    }
    for (i, &n) in model.iter().enumerate() {
        assert_eq!(list.get(i).and_then(Value::as_int), Some(n), "get {i}");
    }
    assert!(list.get(model.len()).is_none());
}

/// Lengths around each shape change: the first leaf, a full root of 32
/// leaves (1024 + 32), the second level, and the third (32768 + 32).
const EDGES: [usize; 12] = [0, 1, 31, 32, 33, 64, 1055, 1056, 1057, 1089, 33_823, 33_824];

fn model(n: usize) -> Vec<i64> {
    (0..n).map(|i| i64::try_from(i).unwrap() * 7).collect()
}

#[test]
fn push_keeps_every_older_version() {
    let all = model(34_000);
    let mut list = List::new();
    let mut versions = Vec::new();
    for (i, &n) in all.iter().enumerate() {
        if EDGES.contains(&i) || EDGES.contains(&(i + 1)) {
            versions.push((i, list.clone()));
        }
        list = list.try_push(Value::int(n)).unwrap();
    }
    same(&list, &all);
    for (n, old) in &versions {
        same(old, &all[..*n]);
    }
}

#[test]
fn set_copies_the_path_and_leaves_the_old_list_alone() {
    let before = model(1100);
    let list = ints(&before);
    for i in [0, 31, 32, 33, 1023, 1024, 1055, 1056, 1057, 1099] {
        let after = list.try_set(i, Value::int(-1)).unwrap().unwrap();
        let mut want = before.clone();
        want[i] = -1;
        same(&after, &want);
        same(&list, &before);
    }
    assert!(list.try_set(1100, Value::int(0)).unwrap().is_none());
    assert!(List::new().try_set(0, Value::int(0)).unwrap().is_none());
}

#[test]
fn take_gives_the_same_list_as_building_it() {
    let all = model(1100);
    let list = pushed(&all);
    let extra: Vec<i64> = (0..70).map(|n| -n).collect();
    for n in (0..=1101).chain([2000]) {
        let taken = list.try_take(n).unwrap();
        let want = &all[..n.min(all.len())];
        same(&taken, want);
        let more = extra
            .iter()
            .fold(taken, |l, &x| l.try_push(Value::int(x)).unwrap());
        let want: Vec<i64> = want.iter().chain(&extra).copied().collect();
        same(&more, &want);
        same(&list, &all);
    }
}

#[test]
fn take_crosses_the_deep_levels() {
    let all = model(33_900);
    let list = ints(&all);
    for n in EDGES.into_iter().chain([1024, 32_768, 32_769, 33_000]) {
        let taken = list.try_take(n).unwrap();
        same(&taken, &all[..n]);
        let grown = (0..40).fold(taken, |l, x| l.try_push(Value::int(x)).unwrap());
        let want: Vec<i64> = all[..n].iter().copied().chain(0..40).collect();
        same(&grown, &want);
    }
}

#[test]
fn a_bulk_build_and_pushes_give_the_same_list() {
    for n in EDGES.into_iter().chain([2047, 2048, 2049]) {
        let all = model(n);
        let (bulk, pushes) = (ints(&all), pushed(&all));
        same(&bulk, &all);
        same(&pushes, &all);
        let more = |l: List| (0..35).fold(l, |l, x| l.try_push(Value::int(x)).unwrap());
        assert_eq!(contents(&more(bulk)), contents(&more(pushes)));
    }
}

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % u64::try_from(n).unwrap()).unwrap()
    }
}

#[test]
fn random_operations_agree_with_a_vec() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let mut pool: Vec<(List, Vec<i64>)> = vec![(List::new(), vec![])];
    let mut next = 0i64;
    for _ in 0..3000 {
        let at = if rng.below(2) == 0 {
            pool.len() - 1
        } else {
            rng.below(pool.len())
        };
        let (list, mut want) = pool[at].clone();
        next += 1;
        let list = match rng.below(10) {
            0..=3 => {
                want.push(next);
                list.try_push(Value::int(next)).unwrap()
            }
            4..=6 => {
                let burst = rng.below(300);
                let mut l = list;
                for k in 0..burst {
                    let n = next * 1000 + i64::try_from(k).unwrap();
                    want.push(n);
                    l = l.try_push(Value::int(n)).unwrap();
                }
                l
            }
            7 | 8 if !want.is_empty() => {
                let i = rng.below(want.len());
                want[i] = -next;
                list.try_set(i, Value::int(-next)).unwrap().unwrap()
            }
            _ => {
                let n = if rng.below(4) == 0 {
                    rng.below(want.len() + 2)
                } else {
                    want.len().saturating_sub(rng.below(70))
                };
                want.truncate(n);
                list.try_take(n).unwrap()
            }
        };
        same(&list, &want);
        if want.len() < 4000 {
            pool.push((list, want));
        }
        let old = rng.below(pool.len());
        let (old_list, old_want) = &pool[old];
        same(old_list, old_want);
    }
    let longest = pool.iter().map(|(_, w)| w.len()).max().unwrap();
    assert!(longest > 1057, "{longest}");
}

fn nested(depth: usize, width: usize) -> Value {
    (0..depth).fold(Value::int(0), |inner, _| {
        let mut items = vec![Value::int(1); width];
        items[0] = inner;
        Value::try_list(List::try_build(items.len(), items.into_iter()).unwrap()).unwrap()
    })
}

#[test]
fn deep_nesting_drops_without_recursion() {
    // A thread of 256 KiB would overflow within a few thousand nested drops.
    let run = |width: usize| {
        thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(move || drop(nested(100_000, width)))
            .unwrap()
            .join()
            .unwrap();
    };
    run(1);
    run(40);
}

#[test]
fn a_million_deep_list_drops_on_a_small_stack() {
    thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(|| drop(nested(1_000_000, 1)))
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn a_chain_that_holds_each_level_twice_drops_on_a_small_stack() {
    thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(|| {
            let chain = (0..100_000).fold(Value::int(0), |inner, _| {
                Value::try_list(List::try_build(2, [inner.clone(), inner].into_iter()).unwrap())
                    .unwrap()
            });
            drop(chain);
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn a_shared_child_survives_the_drop_of_its_parent() {
    let child = Value::try_list(ints(&[1, 2, 3])).unwrap();
    let parent =
        Value::try_list(List::try_build(2, [child.clone(), child.clone()].into_iter()).unwrap())
            .unwrap();
    drop(parent);
    assert_eq!(contents(child.as_list().unwrap()), [1, 2, 3]);
}

#[test]
#[cfg(target_pointer_width = "64")]
fn a_value_is_24_bytes() {
    assert_eq!(std::mem::size_of::<Value>(), 24);
}
