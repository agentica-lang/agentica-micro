//! What two VMs that share no heap need to talk: a bounded `Pipe` of messages
//! each way, and the `Calls` of one VM that wait on it. The target gives the
//! lock and the wake through `Line`.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod calls;
mod pipe;

pub use calls::{Answer, Calls, Received, Sent};
pub use pipe::{End, MAX_REASON, Next, Pipe, Put, Side};

/// One VM's end of a pipe: the lock, and the wake of the other VM. A target
/// implements it over a mutex and a condition variable for each VM, or over a
/// lock and an interrupt between two cores.
///
/// What the target can count on:
///
/// - Only the thread or core that runs a VM calls the `change` of its ends, one
///   call at a time and never from inside another, so the lock need not be
///   reentrant and a VM holds one lock at a time.
/// - `change` does not wait, ask for memory, free it or call the target. At
///   most it copies one message, so the room bounds how long the lock is held:
///   a target that holds its interrupts meanwhile gives a small room.
///
/// What the target has to do:
///
/// - What one side wrote under the lock is seen by the other side under it.
/// - An answer of `true` is news for the other VM. Let go of the lock, then end
///   that VM's wait. News that comes before the wait starts ends it at once, so
///   the wait looks for it under a lock of its own, or a flag that the wait
///   takes back. One news can stand for many, and a wait may also end without.
/// - The VM that gets news calls `Calls::next_done` until it gives `None`. It
///   never touches the other VM, its heap or its calls.
/// - The memory of the pipe belongs to neither heap: the last of the two ends
///   to go frees it, on whichever thread or core that is.
pub trait Line {
    /// Runs `change` on the pipe with the lock held and gives back its result.
    fn change<R>(&self, change: impl FnOnce(&mut Pipe, Side) -> (R, bool)) -> R;
}
