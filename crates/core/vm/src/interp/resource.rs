use alloc::vec::Vec;
use core::mem;

use micro_diag::Code;
use micro_format::LoadError;
use micro_ports::HostRelease;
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
}

/// The host resource table: one slot per live resource, freed at the
/// turn boundary after its last program copy drops.
pub(super) struct Table {
    slots: Vec<Slot>,
    free: Vec<usize>,
    releases: ResourceReleases,
    notices: Vec<HostRelease>,
    cancelled: Vec<u64>,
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
        })
    }

    #[allow(
        clippy::disallowed_methods,
        reason = "free list reserves one position per slot"
    )]
    pub(super) fn insert(&mut self, name: &'static str, id: u64) -> Result<Value, Code> {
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

    #[allow(
        clippy::disallowed_methods,
        reason = "one notice slot and free-list entry per reclaimed slot"
    )]
    pub(super) fn reclaim(&mut self) -> Result<(), Code> {
        while let Some(key) = self.releases.pop() {
            let slot = self.slots.get_mut(key.index).ok_or(INTERNAL)?;
            if slot.generation != key.generation || slot.entry.is_none() {
                return Err(INTERNAL);
            }
            self.notices.try_reserve(1).map_err(|_| HEAP)?;
            let entry = slot.entry.take().ok_or(INTERNAL)?;
            self.notices.push(HostRelease {
                name: entry.name,
                id: entry.id,
            });
            self.free.push(key.index);
        }
        Ok(())
    }

    #[allow(clippy::disallowed_methods, reason = "one slot reserved per ticket")]
    pub(super) fn note_cancelled(&mut self, ticket: u64) -> Result<(), Code> {
        self.cancelled.try_reserve(1).map_err(|_| HEAP)?;
        self.cancelled.push(ticket);
        Ok(())
    }

    pub(super) fn take_notices(&mut self) -> Vec<HostRelease> {
        mem::take(&mut self.notices)
    }

    pub(super) fn take_cancelled(&mut self) -> Vec<u64> {
        mem::take(&mut self.cancelled)
    }

    pub(super) fn stop(&mut self) {
        self.slots.clear();
        self.free.clear();
        while self.releases.pop().is_some() {}
    }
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
