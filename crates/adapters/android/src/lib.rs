//! The Android app: the VM as a library an activity loads. `run` drives a
//! program on its own thread, `surface` is what it shares with the UI
//! thread and `canvas` the `Canvas` host module.

pub mod canvas;
pub mod run;
pub mod surface;

#[cfg(not(test))]
#[global_allocator]
static ALLOCATOR: micro_hosted::heap::Counting = micro_hosted::heap::Counting;
