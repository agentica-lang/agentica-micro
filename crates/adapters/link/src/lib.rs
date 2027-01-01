//! What two VMs that share no heap need to talk: a bounded `Pipe` of messages
//! each way, the `Calls` of one VM that wait on it, the `Link` host module that
//! a program uses, and `drive`, the loop that runs a program with it. The
//! target gives the lock and the wake through `Line`, and the cores through
//! `Machine`. Where two VMs cannot share memory, each has a `Twin` of the pipe.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(test)]
extern crate self as micro_link;
#[cfg(test)]
extern crate std;

mod calls;
mod drive;
mod module;
mod pipe;
mod twin;

pub use calls::{Answer, Calls, Received, Sent};
pub use drive::{Halt, drive};
pub use module::{Functions, Links, MAX_ROOM, Machine};
pub use pipe::{End, MAX_REASON, Next, Pipe, Put, Side};
pub use twin::{Post, Told, Twin};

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
/// - An interrupt handler only sets that flag or wakes its core. It never calls
///   `change`, also not for the VM of its own core, which may hold the lock.
/// - The VM that gets news takes the flag back first and then calls
///   `Calls::next_done` until it gives `None`, so news that comes meanwhile
///   counts for the next time. It never touches the other VM, its heap or its
///   calls.
/// - Every way out of a VM calls `Calls::leave`: its end, a failure, a file that
///   does not load, an early return and a panic. `Links` does it when it drops.
///   The other VM waits for ever without it.
/// - A panic with the lock held must not lock the other VM out. With a `std`
///   mutex take the pipe out of the poison (`PoisonError::into_inner`): a
///   message counts only once it is whole, so the pipe is sound.
/// - The memory of a shared pipe belongs to neither heap: the last of the two
///   ends to go frees it, on whichever thread or core that is. Each `Twin` is of
///   its own VM, and `Post` says what to do when one is gone without `leave`.
pub trait Line {
    /// Runs `change` on the pipe with the lock held and gives back its result.
    fn change<R>(&self, change: impl FnOnce(&mut Pipe, Side) -> (R, bool)) -> R;
}
