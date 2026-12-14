use alloc::vec::Vec;

use micro_diag::Code;
use micro_format::LoadError;
use micro_ports::{HostCancel, HostRelease, HostValue};
use micro_value::{ResourceKey, ResourceReleases, Value};

use super::INTERNAL;
use super::host::{BAD, HEAP};

#[derive(Clone, Copy)]
struct Entry {
    name: &'static str,
    id: u64,
}

struct Slot {
    generation: u64,
    entry: Option<Entry>,
    handles: usize,
}

/// The host resource table: one slot per live (name, id), freed at the
/// turn boundary after its last program copy drops. `notices` keeps room
/// for one release per live slot (a completed host outcome holds its
/// resource in a slot) and `cancelled` for one ticket per open host
/// call, so neither is lost at the heap limit.
pub(super) struct Table {
    slots: Vec<Slot>,
    free: Vec<usize>,
    releases: ResourceReleases,
    notices: Vec<HostRelease>,
    cancelled: Vec<HostCancel>,
    inserts: u64,
}

impl Table {
    pub(super) fn new() -> Result<Self, LoadError> {
        let releases = ResourceReleases::try_new().map_err(|_| LoadError::TooMuchMemory)?;
        Ok(Self {
            slots: Vec::new(),
            free: Vec::new(),
            releases,
            notices: Vec::new(),
            cancelled: Vec::new(),
            inserts: 0,
        })
    }

    fn live(&self) -> usize {
        self.slots.len().saturating_sub(self.free.len())
    }

    /// Room, before a callback runs, for the release of the one resource
    /// its return may hold and the ticket of every open host call plus
    /// this one.
    pub(super) fn reserve_call(&mut self, tickets: usize) -> Result<(), Code> {
        self.notices
            .try_reserve(self.live().saturating_add(1))
            .map_err(|_| HEAP)?;
        self.cancelled
            .try_reserve(tickets.saturating_add(1))
            .map_err(|_| HEAP)
    }

    /// Counts `insert` calls, so a failed conversion can tell whether
    /// the returned resource reached the table.
    pub(super) fn inserts(&self) -> u64 {
        self.inserts
    }

    /// Queues the release of a resource the host returned but the VM
    /// never took, unless the same (name, id) is live here.
    #[allow(
        clippy::disallowed_methods,
        reason = "reserve_call made the room before the call"
    )]
    pub(super) fn release_unclaimed(&mut self, name: &'static str, id: u64) {
        if self.live_slot(name, id).is_none() && self.notices.try_reserve(1).is_ok() {
            self.notices.push(HostRelease { name, id });
        }
    }

    /// The slot of a live (name, id): a scan, as a board holds few.
    fn live_slot(&self, name: &str, id: u64) -> Option<usize> {
        self.slots.iter().position(|slot| {
            slot.entry
                .is_some_and(|entry| entry.name == name && entry.id == id)
        })
    }

    /// A handle for the host resource `id` a conversion takes. A live
    /// (name, id) shares its slot, so the host hears one release after
    /// the last copy drops. If the table cannot take a new id, its
    /// release is queued at once.
    #[allow(
        clippy::disallowed_methods,
        reason = "the notice slot is reserved before the push"
    )]
    pub(super) fn insert(&mut self, name: &'static str, id: u64) -> Result<Value, Code> {
        self.place(name, id).map_err(|(code, unowned)| {
            if unowned {
                self.notices.push(HostRelease { name, id });
            }
            code
        })
    }

    /// A handle for the host resource `id` of a completed host call. On
    /// failure nothing is queued: the host keeps the id.
    pub(super) fn hold(&mut self, name: &'static str, id: u64) -> Result<Value, Code> {
        self.place(name, id).map_err(|(code, _)| code)
    }

    /// The error carries whether the new slot failed after its notice
    /// room was reserved, so the id is owned by no one.
    fn place(&mut self, name: &'static str, id: u64) -> Result<Value, (Code, bool)> {
        if let Some(index) = self.live_slot(name, id) {
            self.inserts = self.inserts.wrapping_add(1);
            let slot = self.slots.get_mut(index).ok_or((INTERNAL, false))?;
            let handles = slot.handles.checked_add(1).ok_or((INTERNAL, false))?;
            let key = ResourceKey {
                index,
                generation: slot.generation,
            };
            let handle =
                Value::try_resource(key, name, &self.releases).map_err(|_| (HEAP, false))?;
            slot.handles = handles;
            return Ok(handle);
        }
        self.notices
            .try_reserve(self.live().saturating_add(1))
            .map_err(|_| (HEAP, false))?;
        self.inserts = self.inserts.wrapping_add(1);
        self.insert_new(name, id).map_err(|code| (code, true))
    }

    #[allow(
        clippy::disallowed_methods,
        reason = "free list reserves one position per slot"
    )]
    fn insert_new(&mut self, name: &'static str, id: u64) -> Result<Value, Code> {
        let new = self.free.last().is_none();
        let index = self.free.last().copied().unwrap_or(self.slots.len());
        let generation = self
            .slots
            .get(index)
            .map_or(Ok(0), |slot| slot.generation.checked_add(1).ok_or(INTERNAL))?;
        if new {
            self.slots.try_reserve(1).map_err(|_| HEAP)?;
            let n = index.saturating_add(1);
            self.free
                .try_reserve(n.saturating_sub(self.free.len()))
                .map_err(|_| HEAP)?;
        }
        let key = ResourceKey { index, generation };
        let handle = Value::try_resource(key, name, &self.releases).map_err(|_| HEAP)?;
        let slot = Slot {
            generation,
            entry: Some(Entry { name, id }),
            handles: 1,
        };
        if new {
            self.slots.push(slot);
        } else {
            *self.slots.get_mut(index).ok_or(INTERNAL)? = slot;
            self.free.pop();
        }
        Ok(handle)
    }

    /// The host id for a live handle of the declared type. A stale key
    /// or a different resource type is a host error (RUNTIME-HOST).
    pub(super) fn lookup(&self, key: ResourceKey, name: &str) -> Result<u64, Code> {
        let entry = self
            .slots
            .get(key.index)
            .filter(|slot| slot.generation == key.generation)
            .and_then(|slot| slot.entry)
            .ok_or(BAD)?;
        if entry.name != name {
            return Err(BAD);
        }
        Ok(entry.id)
    }

    /// Never allocates: `insert` reserved the notice and free-list room.
    #[allow(
        clippy::disallowed_methods,
        reason = "one notice slot and free-list entry per reclaimed slot"
    )]
    pub(super) fn reclaim(&mut self) -> Result<(), Code> {
        loop {
            let Some(key) = self.releases.pop() else {
                return Ok(());
            };
            let slot = self.slots.get_mut(key.index).ok_or(INTERNAL)?;
            if slot.generation != key.generation || slot.entry.is_none() {
                return Err(INTERNAL);
            }
            slot.handles = slot.handles.checked_sub(1).ok_or(INTERNAL)?;
            if slot.handles != 0 {
                continue;
            }
            if self.notices.len() == self.notices.capacity() {
                return Err(INTERNAL);
            }
            let entry = slot.entry.take().ok_or(INTERNAL)?;
            self.notices.push(HostRelease {
                name: entry.name,
                id: entry.id,
            });
            self.free.push(key.index);
        }
    }

    /// Room for one more cancelled ticket, made before its outcome is
    /// taken from the task.
    pub(super) fn reserve_cancel(&mut self) -> Result<(), Code> {
        self.cancelled.try_reserve(1).map_err(|_| HEAP)
    }

    #[allow(
        clippy::disallowed_methods,
        reason = "reserve_call keeps one slot per open host call"
    )]
    pub(super) fn note_cancelled(
        &mut self,
        ticket: u64,
        outcome: Option<Result<HostValue, &'static str>>,
    ) -> Result<(), Code> {
        self.reserve_cancel()?;
        self.cancelled.push(HostCancel { ticket, outcome });
        Ok(())
    }

    pub(super) fn take_notices(&mut self) -> Vec<HostRelease> {
        drain_reserved(&mut self.notices)
    }

    pub(super) fn take_cancelled(&mut self) -> Vec<HostCancel> {
        drain_reserved(&mut self.cancelled)
    }

    pub(super) fn stop(&mut self) {
        self.slots.clear();
        self.free.clear();
        while self.releases.pop().is_some() {}
    }
}

/// Moves the queue out and keeps its reserved room; when the new list
/// does not fit, the queue stays for the next drain.
#[allow(clippy::disallowed_methods, reason = "the room is reserved above")]
fn drain_reserved<T>(queue: &mut Vec<T>) -> Vec<T> {
    let mut out = Vec::new();
    if out.try_reserve_exact(queue.len()).is_err() {
        return Vec::new();
    }
    out.append(queue);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_and_recycled_keys_are_rejected() {
        let mut table = Table::new().expect("table");
        let handle = table.insert("Counter", 7).expect("insert");
        let key = handle.resource_key().expect("key");
        assert_eq!(table.lookup(key, "Counter"), Ok(7));
        assert_eq!(table.lookup(key, "Serial"), Err(BAD));
        assert_eq!(table.lookup(key, "Counter"), Ok(7));
        drop(handle);
        table.reclaim().expect("reclaim");
        assert!(matches!(
            table.take_notices().as_slice(),
            [HostRelease {
                name: "Counter",
                id: 7
            }]
        ));
        assert_eq!(table.lookup(key, "Counter"), Err(BAD));
        let next = table.insert("Counter", 8).expect("insert again");
        let next_key = next.resource_key().expect("key");
        assert_eq!(next_key.index, key.index);
        assert_ne!(next_key.generation, key.generation);
        assert_eq!(table.lookup(key, "Counter"), Err(BAD));
        assert_eq!(table.lookup(next_key, "Counter"), Ok(8));
    }
}
