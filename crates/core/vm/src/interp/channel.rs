#![allow(
    clippy::disallowed_types,
    reason = "waiter queues reserve one slot before pushing"
)]

use alloc::collections::VecDeque;
use alloc::vec::Vec;
use core::mem;

use micro_builtins::Channel as Op;
use micro_diag::Code;
use micro_format::LoadError;
use micro_ports::Host;
use micro_value::{ChannelKey, ChannelReleases, TaskKey, Value};

use super::task::{Scheduler, timeout_deadline};
use super::{At, Fault, Flow, INTERNAL, Turn, Vm, WRONG_TAG};

const FIRST_SLOTS: usize = 8;
const MAX_CAPACITY: i64 = 1_048_576;

#[derive(Default)]
pub(super) struct ChannelWait {
    pub(super) channel: Option<ChannelKey>,
    pub(super) sending: bool,
    pub(super) reserved: bool,
    pub(super) value: Option<Value>,
}

struct Entry {
    value: Value,
}

impl Entry {
    fn empty() -> Self {
        Self {
            value: Value::void(),
        }
    }
}

struct Channel {
    ring: Vec<Entry>,
    head: usize,
    count: usize,
    capacity: usize,
    reserved_values: usize,
    reserved_slots: usize,
    closed: bool,
    reason: Option<Value>,
    receivers: VecDeque<TaskKey>,
    senders: VecDeque<TaskKey>,
}

impl Channel {
    fn new(capacity: usize) -> Result<Self, Code> {
        let slots = capacity.min(FIRST_SLOTS);
        let mut ring = Vec::new();
        ring.try_reserve_exact(slots)
            .map_err(|_| Code::RuntimeHeapLimit)?;
        #[allow(clippy::disallowed_methods, reason = "exact capacity reserved above")]
        ring.resize_with(slots, Entry::empty);
        Ok(Self {
            ring,
            head: 0,
            count: 0,
            capacity,
            reserved_values: 0,
            reserved_slots: 0,
            closed: false,
            reason: None,
            receivers: VecDeque::new(),
            senders: VecDeque::new(),
        })
    }

    fn slots(&self) -> usize {
        self.ring.len()
    }

    fn grow(&mut self, turn: &mut Turn) -> Result<(), Code> {
        let slots = self.slots();
        let mut new_slots = slots.checked_mul(2).ok_or(INTERNAL)?;
        if new_slots > self.capacity && slots < self.capacity {
            new_slots = self.capacity;
        }
        let mut new_ring = Vec::new();
        new_ring
            .try_reserve_exact(new_slots)
            .map_err(|_| Code::RuntimeHeapLimit)?;
        #[allow(clippy::disallowed_methods, reason = "exact capacity reserved above")]
        for k in 0..self.count {
            let idx = self
                .head
                .wrapping_add(k)
                .checked_rem(slots)
                .ok_or(INTERNAL)?;
            let entry = mem::replace(self.ring.get_mut(idx).ok_or(INTERNAL)?, Entry::empty());
            new_ring.push(entry);
        }
        #[allow(clippy::disallowed_methods, reason = "exact capacity reserved above")]
        new_ring.resize_with(new_slots, Entry::empty);
        turn.charge(self.count);
        self.ring = new_ring;
        self.head = 0;
        Ok(())
    }

    fn push_back(&mut self, value: Value, turn: &mut Turn) -> Result<(), Code> {
        if self.count == self.slots() {
            self.grow(turn)?;
        }
        let idx = self
            .head
            .wrapping_add(self.count)
            .checked_rem(self.slots())
            .ok_or(INTERNAL)?;
        *self.ring.get_mut(idx).ok_or(INTERNAL)? = Entry { value };
        self.count = self.count.saturating_add(1);
        Ok(())
    }

    fn pop_front(&mut self) -> Result<Value, Code> {
        let slots = self.slots();
        let entry = mem::replace(
            self.ring.get_mut(self.head).ok_or(INTERNAL)?,
            Entry::empty(),
        );
        self.head = self
            .head
            .wrapping_add(1)
            .checked_rem(slots)
            .ok_or(INTERNAL)?;
        self.count = self.count.saturating_sub(1);
        Ok(entry.value)
    }

    fn pop_live_receiver(&mut self, scheduler: &Scheduler) -> Option<TaskKey> {
        while let Some(task) = self.receivers.pop_front() {
            if scheduler.is_waiting(task) {
                return Some(task);
            }
        }
        None
    }

    fn pop_live_sender(&mut self, scheduler: &Scheduler) -> Option<TaskKey> {
        while let Some(task) = self.senders.pop_front() {
            if scheduler.is_waiting(task) {
                return Some(task);
            }
        }
        None
    }

    fn wake_all_senders(&mut self, scheduler: &mut Scheduler) {
        while let Some(task) = self.senders.pop_front() {
            scheduler.wake(task);
        }
    }

    fn wake_all_receivers(&mut self, scheduler: &mut Scheduler) {
        while let Some(task) = self.receivers.pop_front() {
            scheduler.wake(task);
        }
    }

    fn reserve_value(&mut self, scheduler: &mut Scheduler, value: Value) -> Result<bool, Code> {
        let Some(task) = self.pop_live_receiver(scheduler) else {
            return Ok(false);
        };
        let slot = scheduler.task(task)?;
        slot.channel.value = Some(value);
        slot.channel.reserved = true;
        scheduler.wake(task);
        Ok(true)
    }

    fn reserve_slot(&mut self, scheduler: &mut Scheduler) -> Result<bool, Code> {
        let Some(task) = self.pop_live_sender(scheduler) else {
            return Ok(false);
        };
        scheduler.task(task)?.channel.reserved = true;
        scheduler.wake(task);
        Ok(true)
    }

    fn offer_slot(&mut self, scheduler: &mut Scheduler) -> Result<(), Code> {
        if self.count.saturating_add(self.reserved_slots) < self.capacity
            && self.reserve_slot(scheduler)?
        {
            self.reserved_slots = self.reserved_slots.saturating_add(1);
        }
        Ok(())
    }

    fn deliver(
        &mut self,
        scheduler: &mut Scheduler,
        value: Value,
        has_slot: bool,
        turn: &mut Turn,
    ) -> Result<bool, Code> {
        if self.reserve_value(scheduler, value.clone())? {
            self.reserved_values = self.reserved_values.saturating_add(1);
            return Ok(true);
        }
        if !has_slot && self.count.saturating_add(self.reserved_slots) >= self.capacity {
            return Ok(false);
        }
        self.push_back(value, turn)?;
        Ok(true)
    }

    fn take(&mut self, scheduler: &mut Scheduler) -> Result<Value, Code> {
        let value = self.pop_front()?;
        self.offer_slot(scheduler)?;
        Ok(value)
    }

    fn drained(&mut self, scheduler: &mut Scheduler) {
        if self.closed && self.count == 0 && self.reserved_values == 0 {
            self.wake_all_receivers(scheduler);
        }
    }

    fn park_sender(
        &mut self,
        key: ChannelKey,
        task: TaskKey,
        scheduler: &mut Scheduler,
    ) -> Result<(), Code> {
        self.senders
            .try_reserve(1)
            .map_err(|_| Code::RuntimeHeapLimit)?;
        let wait = &mut scheduler.task(task)?.channel;
        wait.channel = Some(key);
        wait.sending = true;
        wait.reserved = false;
        wait.value = None;
        self.senders.push_back(task);
        Ok(())
    }

    fn park_receiver(
        &mut self,
        key: ChannelKey,
        task: TaskKey,
        scheduler: &mut Scheduler,
    ) -> Result<(), Code> {
        self.receivers
            .try_reserve(1)
            .map_err(|_| Code::RuntimeHeapLimit)?;
        let wait = &mut scheduler.task(task)?.channel;
        wait.channel = Some(key);
        wait.sending = false;
        wait.reserved = false;
        wait.value = None;
        self.receivers.push_back(task);
        Ok(())
    }
}

struct Slot {
    generation: u64,
    channel: Option<Channel>,
}

pub(super) struct ChannelTable {
    slots: Vec<Slot>,
    free: Vec<usize>,
    releases: ChannelReleases,
}

impl ChannelTable {
    pub(super) fn new() -> Result<Self, LoadError> {
        let releases = ChannelReleases::try_new().map_err(|_| LoadError::TooMuchMemory)?;
        Ok(Self {
            slots: Vec::new(),
            free: Vec::new(),
            releases,
        })
    }

    fn get_mut(&mut self, key: ChannelKey) -> Result<&mut Channel, Code> {
        self.slots
            .get_mut(key.index)
            .filter(|slot| slot.generation == key.generation)
            .and_then(|slot| slot.channel.as_mut())
            .ok_or(INTERNAL)
    }

    #[allow(
        clippy::disallowed_methods,
        reason = "free list reserves one position per slot"
    )]
    fn insert(&mut self, channel: Channel) -> Result<Value, Code> {
        let new = self.free.last().is_none();
        let index = self.free.last().copied().unwrap_or(self.slots.len());
        let generation = self
            .slots
            .get(index)
            .map_or(Ok(0), |slot| slot.generation.checked_add(1).ok_or(INTERNAL))?;
        if new {
            self.slots
                .try_reserve(1)
                .map_err(|_| Code::RuntimeHeapLimit)?;
            let n = index.saturating_add(1);
            self.free
                .try_reserve(n.saturating_sub(self.free.len()))
                .map_err(|_| Code::RuntimeHeapLimit)?;
        }
        let key = ChannelKey { index, generation };
        let handle = Value::try_channel(key, &self.releases).map_err(|_| Code::RuntimeHeapLimit)?;
        let slot = Slot {
            generation,
            channel: Some(channel),
        };
        if new {
            self.slots.push(slot);
        } else {
            *self.slots.get_mut(index).ok_or(INTERNAL)? = slot;
            self.free.pop();
        }
        Ok(handle)
    }

    #[allow(clippy::disallowed_methods, reason = "one free-list entry per slot")]
    pub(super) fn reclaim(&mut self) -> Result<(), Code> {
        while let Some(key) = self.releases.pop() {
            let slot = self.slots.get_mut(key.index).ok_or(INTERNAL)?;
            if slot.generation != key.generation || slot.channel.is_none() {
                return Err(INTERNAL);
            }
            slot.channel = None;
            self.free.push(key.index);
        }
        Ok(())
    }

    pub(super) fn remove_waiter(&mut self, task: TaskKey, wait: &ChannelWait) -> Result<(), Code> {
        let channel = self.get_mut(wait.channel.ok_or(INTERNAL)?)?;
        let queue = if wait.sending {
            &mut channel.senders
        } else {
            &mut channel.receivers
        };
        queue.retain(|queued| *queued != task);
        Ok(())
    }

    pub(super) fn stop(&mut self) {
        self.slots.clear();
        self.free.clear();
        while self.releases.pop().is_some() {}
    }
}

impl Vm<'_> {
    pub(super) fn channel_builtin<H: Host>(
        &mut self,
        host: &H,
        op: Op,
        start: usize,
        turn: &mut Turn,
    ) -> Result<Flow, Fault> {
        match op {
            Op::New0 => {
                let channel = Channel::new(usize::MAX)?;
                let value = self.channels.insert(channel)?;
                *self.register_mut(0, start)? = value;
                Ok(Flow::Next)
            }
            Op::New1 => {
                let capacity = self.register(0, start)?.as_int().ok_or(WRONG_TAG)?;
                if !(1..=MAX_CAPACITY).contains(&capacity) {
                    return Err(Fault {
                        code: Code::RuntimeInvalidCount,
                        at: At::Offset(1),
                    });
                }
                let capacity = usize::try_from(capacity).map_err(|_| INTERNAL)?;
                let channel = Channel::new(capacity)?;
                let value = self.channels.insert(channel)?;
                *self.register_mut(0, start)? = value;
                Ok(Flow::Next)
            }
            Op::Close1 => {
                let key = self.register(0, start)?.channel_key().ok_or(WRONG_TAG)?;
                self.shut_channel(key, None)?;
                *self.register_mut(0, start)? = Value::void();
                Ok(Flow::Next)
            }
            Op::Close2 => {
                let key = self.register(0, start)?.channel_key().ok_or(WRONG_TAG)?;
                let reason = self.register(0, start.saturating_add(1))?.clone();
                if !reason.is_error() {
                    return Err(WRONG_TAG);
                }
                self.shut_channel(key, Some(reason))?;
                *self.register_mut(0, start)? = Value::void();
                Ok(Flow::Next)
            }
            Op::Closed => {
                let key = self.register(0, start)?.channel_key().ok_or(WRONG_TAG)?;
                let closed = self.channels.get_mut(key)?.closed;
                *self.register_mut(0, start)? = Value::bool(closed);
                Ok(Flow::Next)
            }
            Op::Empty => {
                let key = self.register(0, start)?.channel_key().ok_or(WRONG_TAG)?;
                let ch = self.channels.get_mut(key)?;
                let empty = ch.count == 0 && ch.reserved_values == 0;
                *self.register_mut(0, start)? = Value::bool(empty);
                Ok(Flow::Next)
            }
            Op::Send => {
                let key = self.register(0, start)?.channel_key().ok_or(WRONG_TAG)?;
                let value = self.register(0, start.saturating_add(1))?.clone();
                let timeout = self
                    .register(0, start.saturating_add(2))?
                    .as_int()
                    .ok_or(WRONG_TAG)?;
                if timeout < 0 {
                    self.note = Some("channel timeout must be nonnegative".into());
                    return Err(Fault {
                        code: Code::RuntimeInvalidDuration,
                        at: At::Offset(3),
                    });
                }
                let flow = self.channel_send(key, value, turn, start, timeout == 0)?;
                if matches!(flow, Flow::Park) {
                    self.scheduler.park_channel(timeout_deadline(
                        host.now_ns(),
                        timeout.unsigned_abs(),
                        false,
                    ))?;
                }
                Ok(flow)
            }
            Op::Recv => {
                let key = self.register(0, start)?.channel_key().ok_or(WRONG_TAG)?;
                let timeout = self
                    .register(0, start.saturating_add(1))?
                    .as_int()
                    .ok_or(WRONG_TAG)?;
                if timeout < 0 {
                    self.note = Some("channel timeout must be nonnegative".into());
                    return Err(Fault {
                        code: Code::RuntimeInvalidDuration,
                        at: At::Offset(2),
                    });
                }
                let flow = self.channel_recv(key, start, timeout == 0)?;
                if matches!(flow, Flow::Park) {
                    self.scheduler.park_channel(timeout_deadline(
                        host.now_ns(),
                        timeout.unsigned_abs(),
                        false,
                    ))?;
                }
                Ok(flow)
            }
        }
    }

    fn shut_channel(&mut self, key: ChannelKey, reason: Option<Value>) -> Result<(), Code> {
        let ch = self.channels.get_mut(key)?;
        if !ch.closed {
            ch.closed = true;
            ch.reason = reason;
            ch.reserved_slots = 0;
            ch.wake_all_senders(&mut self.scheduler);
            ch.drained(&mut self.scheduler);
        }
        Ok(())
    }

    fn closed_result(&self, reason: Option<&Value>) -> Result<Value, Fault> {
        if let Some(reason) = reason {
            return Value::try_result(false, reason.clone())
                .map_err(|_| Code::RuntimeHeapLimit.into());
        }
        let message = Value::try_string("channel: closed")
            .map_err(|_| Fault::from(Code::RuntimeHeapLimit))?;
        if let Some(kit) = &self.error_kit {
            kit.builtin_failure("channel.closed", message, &self.call_place()?)
                .map_err(Fault::from)
        } else {
            Value::try_result(false, message).map_err(|_| Code::RuntimeHeapLimit.into())
        }
    }

    fn channel_timeout(&mut self, active: TaskKey, start: usize) -> Result<Flow, Fault> {
        self.scheduler.task(active)?.channel = ChannelWait::default();
        let message =
            Value::try_string("channel: timed out").map_err(|_| Code::RuntimeHeapLimit)?;
        let result = if let Some(kit) = &self.error_kit {
            kit.builtin_failure("channel.timeout", message, &self.call_place()?)?
        } else {
            Value::try_result(false, message).map_err(|_| Code::RuntimeHeapLimit)?
        };
        *self.register_mut(0, start)? = result;
        Ok(Flow::Next)
    }

    fn channel_send(
        &mut self,
        key: ChannelKey,
        value: Value,
        turn: &mut Turn,
        start: usize,
        nonblocking: bool,
    ) -> Result<Flow, Fault> {
        let active = self.scheduler.active_key()?;
        let ch = self.channels.get_mut(key)?;
        let task = self.scheduler.task(active)?;
        let resumed = task.channel.channel == Some(key);
        let reserved = task.channel.reserved;
        if resumed && !ch.closed && reserved {
            task.channel = ChannelWait::default();
            ch.reserved_slots = ch.reserved_slots.saturating_sub(1);
            ch.deliver(&mut self.scheduler, value, true, turn)?;
            ch.offer_slot(&mut self.scheduler)?;
            *self.register_mut(0, start)? =
                Value::try_result(true, Value::void()).map_err(|_| Code::RuntimeHeapLimit)?;
            return Ok(Flow::Next);
        }
        if ch.closed {
            task.channel = ChannelWait::default();
            let reason = ch.reason.clone();
            let result = self.closed_result(reason.as_ref())?;
            *self.register_mut(0, start)? = result;
            return Ok(Flow::Next);
        }
        if ch.deliver(&mut self.scheduler, value, false, turn)? {
            self.scheduler.task(active)?.channel = ChannelWait::default();
            *self.register_mut(0, start)? =
                Value::try_result(true, Value::void()).map_err(|_| Code::RuntimeHeapLimit)?;
            return Ok(Flow::Next);
        }
        if resumed || nonblocking {
            return self.channel_timeout(active, start);
        }
        ch.park_sender(key, active, &mut self.scheduler)?;
        Ok(Flow::Park)
    }

    fn channel_recv(
        &mut self,
        key: ChannelKey,
        start: usize,
        nonblocking: bool,
    ) -> Result<Flow, Fault> {
        let active = self.scheduler.active_key()?;
        let ch = self.channels.get_mut(key)?;
        let task = self.scheduler.task(active)?;
        let resumed = task.channel.channel == Some(key);
        if resumed && task.channel.reserved {
            let value = task.channel.value.take().ok_or(INTERNAL)?;
            task.channel = ChannelWait::default();
            ch.reserved_values = ch.reserved_values.saturating_sub(1);
            ch.drained(&mut self.scheduler);
            *self.register_mut(0, start)? =
                Value::try_result(true, value).map_err(|_| Code::RuntimeHeapLimit)?;
            return Ok(Flow::Next);
        }
        if ch.count > 0 {
            task.channel = ChannelWait::default();
            let value = ch.take(&mut self.scheduler)?;
            *self.register_mut(0, start)? =
                Value::try_result(true, value).map_err(|_| Code::RuntimeHeapLimit)?;
            return Ok(Flow::Next);
        }
        if ch.closed && ch.reserved_values == 0 {
            task.channel = ChannelWait::default();
            let reason = ch.reason.clone();
            let result = self.closed_result(reason.as_ref())?;
            *self.register_mut(0, start)? = result;
            return Ok(Flow::Next);
        }
        if resumed || nonblocking {
            return self.channel_timeout(active, start);
        }
        ch.park_receiver(key, active, &mut self.scheduler)?;
        Ok(Flow::Park)
    }
}
