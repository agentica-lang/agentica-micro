//! How many times a `Value` was cloned and let go (feature `profile`). One
//! pair of counts for the process: two VMs that run at once share it. It
//! wraps, so read it as a difference.

use core::sync::atomic::{AtomicUsize, Ordering::Relaxed};

static CLONES: AtomicUsize = AtomicUsize::new(0);
static DROPS: AtomicUsize = AtomicUsize::new(0);

/// A load and a store, because Cortex-M0 has no atomic add.
fn count(counter: &AtomicUsize) {
    counter.store(counter.load(Relaxed).wrapping_add(1), Relaxed);
}

pub(crate) fn cloned() {
    count(&CLONES);
}

pub(crate) fn dropped() {
    count(&DROPS);
}

pub fn clones_and_drops() -> (usize, usize) {
    (CLONES.load(Relaxed), DROPS.load(Relaxed))
}
