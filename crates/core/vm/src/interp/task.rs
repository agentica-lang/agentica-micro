use alloc::string::String;
use alloc::vec::Vec;
use core::mem;

use micro_builtins::Task;
use micro_diag::{Code, Diagnostic};
use micro_format::LoadError;
use micro_ports::{Host, HostValue};
use micro_value::{TaskKey, TaskRef, TaskReleases, Value};

use super::{At, Fault, Flow, Frame, INTERNAL, TURN_STEPS, Turn, Vm, WRONG_TAG, native};
use crate::run::{Exit, Status, Wait};

const NS_PER_MS: u64 = 1_000_000;

const COARSE_WAIT_MS: u64 = 1000;

const MAIN: TaskKey = TaskKey {
    index: 0,
    generation: 0,
};

#[derive(Default)]
pub(super) struct State {
    pub(super) registers: Vec<Value>,
    pub(super) frames: Vec<Frame>,
    pub(super) natives: Vec<native::Active>,
    pub(super) span: u32,
    pub(super) spawn_span: Option<u32>,
    pub(super) stdin_seen: u64,
    pub(super) result: Option<Value>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Parked {
    Await {
        target: TaskKey,
        timed: bool,
    },
    Channel,
    Sleep,
    Stdin,
    Net,
    /// `resource` is the resource type the call returns, if any.
    Host {
        ticket: u64,
        resource: Option<&'static str>,
    },
}

#[derive(Clone, Copy)]
struct WaitLinks {
    previous: Option<TaskKey>,
    next: Option<TaskKey>,
}

#[derive(Default)]
pub(super) struct WaitQueue {
    head: Option<TaskKey>,
    tail: Option<TaskKey>,
}

impl WaitQueue {
    fn is_empty(&self) -> bool {
        self.head.is_none()
    }

    pub(super) fn push_back(
        &mut self,
        scheduler: &mut Scheduler,
        key: TaskKey,
    ) -> Result<(), Code> {
        let task = scheduler.task(key)?;
        if task.wait_links.is_some() {
            return Err(INTERNAL);
        }
        task.wait_links = Some(WaitLinks {
            previous: self.tail,
            next: None,
        });
        if let Some(tail) = self.tail {
            scheduler
                .task(tail)?
                .wait_links
                .as_mut()
                .ok_or(INTERNAL)?
                .next = Some(key);
        } else {
            self.head = Some(key);
        }
        self.tail = Some(key);
        Ok(())
    }

    pub(super) fn remove(&mut self, scheduler: &mut Scheduler, key: TaskKey) -> Result<(), Code> {
        let WaitLinks { previous, next } =
            scheduler.task(key)?.wait_links.take().ok_or(INTERNAL)?;
        if let Some(previous) = previous {
            scheduler
                .task(previous)?
                .wait_links
                .as_mut()
                .ok_or(INTERNAL)?
                .next = next;
        } else {
            self.head = next;
        }
        if let Some(next) = next {
            scheduler
                .task(next)?
                .wait_links
                .as_mut()
                .ok_or(INTERNAL)?
                .previous = previous;
        } else {
            self.tail = previous;
        }
        Ok(())
    }

    pub(super) fn pop_front(&mut self, scheduler: &mut Scheduler) -> Result<Option<TaskKey>, Code> {
        if let Some(key) = self.head {
            self.remove(scheduler, key)?;
            return Ok(Some(key));
        }
        Ok(None)
    }

    pub(super) fn wake_all(&mut self, scheduler: &mut Scheduler) -> Result<(), Code> {
        while let Some(key) = self.pop_front(scheduler)? {
            scheduler.wake(key)?;
        }
        Ok(())
    }
}

struct Crash {
    order: u64,
    text: Value,
    observed: bool,
}

enum Completion {
    Returned(Option<Value>),
    Cancelled,
    Crashed(Crash),
}

#[derive(Default)]
struct Family {
    parent: Option<TaskKey>,
    children: Option<TaskKey>,
    siblings: Option<WaitLinks>,
}

pub(super) struct TaskSlot {
    identity: TaskRef,
    owner: Option<Value>,
    family: Family,
    completion: Option<Completion>,
    cancelled: bool,
    state: State,
    waiters: WaitQueue,
    wait_links: Option<WaitLinks>,
    parked: Option<Parked>,
    timer_index: Option<usize>,
    await_timed_out: bool,
    pub(super) channel: super::channel::ChannelWait,
    host_outcome: Option<HostOutcome>,
    pub(super) net: Option<super::net::NetWait>,
}

/// A completed host call its task has not read yet. `held` keeps the
/// resource of the outcome in the table until the task reads it or the
/// outcome drops.
pub(super) struct HostOutcome {
    pub(super) ticket: u64,
    pub(super) outcome: Result<HostValue, &'static str>,
    pub(super) held: Option<Value>,
}

fn host_ticket(task: &TaskSlot) -> Option<u64> {
    match (task.parked, &task.host_outcome) {
        (Some(Parked::Host { ticket, .. }), _) => Some(ticket),
        (_, Some(outcome)) => Some(outcome.ticket),
        _ => None,
    }
}

struct Slot {
    generation: u64,
    task: Option<TaskSlot>,
}

#[derive(Clone, Copy)]
struct Timer {
    deadline_ms: u64,
    seq: u64,
    task: TaskKey,
}

impl Timer {
    fn before(self, other: Self) -> bool {
        (self.deadline_ms, self.seq) < (other.deadline_ms, other.seq)
    }
}

#[derive(Default)]
struct Timers {
    heap: Vec<Timer>,
    seq: u64,
}

impl Timers {
    fn next_due_ms(&self) -> Option<u64> {
        self.heap.first().map(|timer| timer.deadline_ms)
    }

    fn next_due_ns(&self) -> Option<u64> {
        self.next_due_ms().and_then(|ms| ms.checked_mul(NS_PER_MS))
    }

    #[allow(
        clippy::disallowed_methods,
        reason = "timer slot is reserved before push"
    )]
    fn arm(&mut self, slots: &mut [Slot], task: TaskKey, deadline_ms: u64) -> Result<(), Code> {
        self.seq = self.seq.checked_add(1).ok_or(INTERNAL)?;
        self.heap
            .try_reserve(1)
            .map_err(|_| Code::RuntimeHeapLimit)?;
        let index = self.heap.len();
        Self::set_index(slots, task, Some(index));
        self.heap.push(Timer {
            deadline_ms,
            seq: self.seq,
            task,
        });
        self.sift_up(slots, index);
        Ok(())
    }

    fn pop_due(&mut self, slots: &mut [Slot], now_ms: u64) -> Option<TaskKey> {
        let first = self.heap.first()?;
        if first.deadline_ms > now_ms {
            return None;
        }
        Some(self.remove(slots, 0))
    }

    fn set_index(slots: &mut [Slot], task: TaskKey, index: Option<usize>) {
        if let Some(task) = slot_task(slots, task) {
            task.timer_index = index;
        }
    }

    fn remove(&mut self, slots: &mut [Slot], index: usize) -> TaskKey {
        let removed = self.heap.swap_remove(index);
        Self::set_index(slots, removed.task, None);
        if let Some(&moved) = self.heap.get(index) {
            Self::set_index(slots, moved.task, Some(index));
            if moved.before(removed) {
                self.sift_up(slots, index);
            } else {
                self.sift_down(slots, index);
            }
        }
        removed.task
    }

    fn swap(&mut self, slots: &mut [Slot], left: (usize, Timer), right: (usize, Timer)) {
        self.heap.swap(left.0, right.0);
        Self::set_index(slots, left.1.task, Some(right.0));
        Self::set_index(slots, right.1.task, Some(left.0));
    }

    fn sift_up(&mut self, slots: &mut [Slot], mut index: usize) {
        while index > 0 {
            let parent = index.saturating_sub(1) / 2;
            let Some(&child) = self.heap.get(index) else {
                break;
            };
            let Some(&up) = self.heap.get(parent) else {
                break;
            };
            if !child.before(up) {
                break;
            }
            self.swap(slots, (index, child), (parent, up));
            index = parent;
        }
    }

    fn sift_down(&mut self, slots: &mut [Slot], mut index: usize) {
        loop {
            let left = index.saturating_mul(2).saturating_add(1);
            let Some(&(mut best_timer)) = self.heap.get(left) else {
                break;
            };
            let mut best = left;
            let right = left.saturating_add(1);
            if let Some(&r) = self.heap.get(right)
                && r.before(best_timer)
            {
                best = right;
                best_timer = r;
            }
            let Some(&cur) = self.heap.get(index) else {
                break;
            };
            if !best_timer.before(cur) {
                break;
            }
            self.swap(slots, (index, cur), (best, best_timer));
            index = best;
        }
    }
}

fn slot_task(slots: &mut [Slot], key: TaskKey) -> Option<&mut TaskSlot> {
    slots
        .get_mut(key.index)
        .filter(|slot| slot.generation == key.generation)
        .and_then(|slot| slot.task.as_mut())
}

pub(super) struct Scheduler {
    slots: Vec<Slot>,
    free: Vec<usize>,
    ready: WaitQueue,
    stdin: WaitQueue,
    timers: Timers,
    pending_channel_timer: Option<(TaskKey, u64)>,
    releases: TaskReleases,
    active: Option<TaskKey>,
    remaining: u32,
    last_id: i64,
    pending: i64,
    crash_order: u64,
    unobserved: u64,
    first_dropped: Option<Crash>,
}

impl Scheduler {
    #[allow(clippy::disallowed_methods, reason = "the initial slot was reserved")]
    pub(super) fn new() -> Result<Self, LoadError> {
        let releases = TaskReleases::try_new().map_err(|_| LoadError::TooMuchMemory)?;
        let identity = TaskRef::try_new(MAIN, 1).map_err(|_| LoadError::TooMuchMemory)?;
        let mut slots = Vec::new();
        super::reserve(&mut slots, 1)?;
        slots.push(Slot {
            generation: 0,
            task: Some(TaskSlot {
                identity,
                owner: None,
                family: Family::default(),
                completion: None,
                cancelled: false,
                state: State::default(),
                waiters: WaitQueue::default(),
                wait_links: None,
                parked: None,
                timer_index: None,
                await_timed_out: false,
                channel: super::channel::ChannelWait::default(),
                host_outcome: None,
                net: None,
            }),
        });
        Ok(Self {
            slots,
            free: Vec::new(),
            ready: WaitQueue::default(),
            stdin: WaitQueue::default(),
            timers: Timers::default(),
            pending_channel_timer: None,
            releases,
            active: Some(MAIN),
            remaining: TURN_STEPS,
            last_id: 1,
            pending: 0,
            crash_order: 0,
            unobserved: 0,
            first_dropped: None,
        })
    }

    pub(super) fn active_key(&self) -> Result<TaskKey, Code> {
        self.active.ok_or(INTERNAL)
    }

    pub(super) fn task(&mut self, key: TaskKey) -> Result<&mut TaskSlot, Code> {
        slot_task(&mut self.slots, key).ok_or(INTERNAL)
    }

    fn with_run_queue<T>(
        &mut self,
        stdin: bool,
        action: impl FnOnce(&mut WaitQueue, &mut Self) -> Result<T, Code>,
    ) -> Result<T, Code> {
        let queue = if stdin {
            &mut self.stdin
        } else {
            &mut self.ready
        };
        let mut queue = mem::take(queue);
        let result = action(&mut queue, self);
        if stdin {
            self.stdin = queue;
        } else {
            self.ready = queue;
        }
        result
    }

    fn enqueue(&mut self, key: TaskKey) -> Result<(), Code> {
        self.with_run_queue(false, |queue, scheduler| queue.push_back(scheduler, key))
    }

    pub(super) fn wake(&mut self, key: TaskKey) -> Result<(), Code> {
        if self.task(key)?.parked.take().is_some() {
            self.disarm(key);
            self.enqueue(key)?;
        }
        Ok(())
    }

    fn disarm(&mut self, key: TaskKey) {
        if let Some(index) = slot_task(&mut self.slots, key).and_then(|task| task.timer_index) {
            self.timers.remove(&mut self.slots, index);
        } else if self
            .pending_channel_timer
            .is_some_and(|(task, _)| task == key)
        {
            self.pending_channel_timer = None;
        }
    }

    pub(super) fn arm_timer(&mut self, key: TaskKey, deadline_ms: u64) -> Result<(), Code> {
        self.timers.arm(&mut self.slots, key, deadline_ms)
    }

    fn start_pending_channel_timer(&mut self, host: &impl Host) -> Result<Option<u64>, Code> {
        let Some((key, timeout_ms)) = self.pending_channel_timer.take() else {
            return Ok(None);
        };
        if timeout_ms >= COARSE_WAIT_MS
            && let Some(sample) = host.coarse()
        {
            let start = sample
                .now_ms
                .saturating_add(sample.tick_ms.saturating_mul(2))
                .saturating_add(2);
            self.arm_timer(key, timer_deadline(start, timeout_ms))?;
            return Ok(None);
        }
        let now_ms = timer_now_ms(host);
        self.arm_timer(key, timer_deadline(now_ms, timeout_ms))?;
        Ok(Some(now_ms))
    }

    pub(super) fn park_channel(&mut self, host: &impl Host, timeout_ms: u64) -> Result<(), Code> {
        let key = self.active_key()?;
        self.start_pending_channel_timer(host)?;
        self.task(key)?.parked = Some(Parked::Channel);
        self.pending_channel_timer = Some((key, timeout_ms));
        Ok(())
    }

    pub(super) fn park_net(&mut self, key: TaskKey, wait: super::net::NetWait) -> Result<(), Code> {
        let task = self.task(key)?;
        task.net = Some(wait);
        task.parked = Some(Parked::Net);
        Ok(())
    }

    pub(super) fn park_host(
        &mut self,
        key: TaskKey,
        ticket: u64,
        resource: Option<&'static str>,
    ) -> Result<bool, Code> {
        if self.host_tickets().any(|taken| taken == ticket) {
            return Ok(false);
        }
        self.task(key)?.parked = Some(Parked::Host { ticket, resource });
        Ok(true)
    }

    pub(super) fn take_host_outcome(&mut self, key: TaskKey) -> Result<Option<HostOutcome>, Code> {
        Ok(self.task(key)?.host_outcome.take())
    }

    /// The task parked on `ticket` and the resource type its call returns.
    pub(super) fn host_parked(&self, ticket: u64) -> Option<(TaskKey, Option<&'static str>)> {
        self.slots.iter().find_map(|slot| {
            let task = slot.task.as_ref()?;
            match task.parked {
                Some(Parked::Host {
                    ticket: parked,
                    resource,
                }) if parked == ticket => Some((task.identity.key(), resource)),
                _ => None,
            }
        })
    }

    pub(super) fn complete_hosted(
        &mut self,
        key: TaskKey,
        outcome: HostOutcome,
    ) -> Result<(), Code> {
        self.task(key)?.host_outcome = Some(outcome);
        self.wake(key)
    }

    pub(super) fn host_waiting(&self) -> bool {
        self.slots.iter().any(|slot| {
            matches!(
                slot.task.as_ref().and_then(|task| task.parked),
                Some(Parked::Host { .. })
            )
        })
    }

    /// The ticket of every open host call, with the outcome a completed
    /// one holds, taken from its task (its held handle drops).
    fn take_host_waits(
        &mut self,
    ) -> impl Iterator<Item = (u64, Option<Result<HostValue, &'static str>>)> + '_ {
        self.slots.iter_mut().filter_map(|slot| {
            let task = slot.task.as_mut()?;
            let ticket = host_ticket(task)?;
            Some((
                ticket,
                task.host_outcome.take().map(|stored| stored.outcome),
            ))
        })
    }

    /// The ticket of each host call still open: parked, or completed but
    /// not yet consumed by its task.
    pub(super) fn host_tickets(&self) -> impl Iterator<Item = u64> + '_ {
        self.slots
            .iter()
            .filter_map(|slot| host_ticket(slot.task.as_ref()?))
    }

    fn await_cycle(
        &mut self,
        caller: TaskKey,
        mut target: TaskKey,
        turn: &mut Turn,
    ) -> Result<bool, Code> {
        while target != caller {
            turn.charge(1);
            let Some(Parked::Await {
                target: next,
                timed: false,
            }) = self.task(target)?.parked
            else {
                return Ok(false);
            };
            target = next;
        }
        Ok(true)
    }

    #[allow(
        clippy::disallowed_methods,
        reason = "growth reserves all scheduler queues"
    )]
    fn insert(&mut self, state: State) -> Result<Value, Code> {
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
        let id = self.last_id.checked_add(1).ok_or(INTERNAL)?;
        let key = TaskKey { index, generation };
        let identity = TaskRef::try_new(key, id).map_err(|_| Code::RuntimeHeapLimit)?;
        let handle = Value::try_task(identity.clone(), &self.releases)
            .map_err(|_| Code::RuntimeHeapLimit)?;
        let slot = Slot {
            generation,
            task: Some(TaskSlot {
                identity,
                owner: Some(handle.clone()),
                family: Family::default(),
                completion: None,
                cancelled: false,
                state,
                waiters: WaitQueue::default(),
                wait_links: None,
                parked: None,
                timer_index: None,
                await_timed_out: false,
                channel: super::channel::ChannelWait::default(),
                host_outcome: None,
                net: None,
            }),
        };
        if new {
            self.slots.push(slot);
        } else {
            *self.slots.get_mut(index).ok_or(INTERNAL)? = slot;
            self.free.pop();
        }
        self.last_id = id;
        self.pending = self.pending.saturating_add(1);
        self.enqueue(key)?;
        Ok(handle)
    }

    #[allow(clippy::disallowed_methods, reason = "one free-list entry per slot")]
    fn reclaim(&mut self) -> Result<(), Code> {
        while let Some(key) = self.releases.pop() {
            let slot = self.slots.get_mut(key.index).ok_or(INTERNAL)?;
            if slot.generation != key.generation
                || slot.task.as_ref().is_none_or(|task| task.identity.alive())
            {
                return Err(INTERNAL);
            }
            if let Some(mut task) = slot.task.take()
                && let Some(Completion::Crashed(crash)) = task.completion.take()
                && !crash.observed
                && self
                    .first_dropped
                    .as_ref()
                    .is_none_or(|first| crash.order < first.order)
            {
                self.first_dropped = Some(crash);
            }
            self.free.push(key.index);
        }
        Ok(())
    }

    fn with_await_waiters(
        &mut self,
        target: TaskKey,
        action: impl FnOnce(&mut WaitQueue, &mut Self) -> Result<(), Code>,
    ) -> Result<(), Code> {
        let mut waiters = mem::take(&mut self.task(target)?.waiters);
        let result = action(&mut waiters, self);
        self.task(target)?.waiters = waiters;
        result
    }

    fn adopt(&mut self, parent: TaskKey, child: TaskKey) -> Result<(), Code> {
        let next = self.task(parent)?.family.children.replace(child);
        let family = &mut self.task(child)?.family;
        family.parent = Some(parent);
        family.siblings = Some(WaitLinks {
            previous: None,
            next,
        });
        if let Some(next) = next {
            self.task(next)?
                .family
                .siblings
                .as_mut()
                .ok_or(INTERNAL)?
                .previous = Some(child);
        }
        Ok(())
    }

    fn leave_parent(&mut self, key: TaskKey) -> Result<Option<TaskKey>, Code> {
        let family = &mut self.task(key)?.family;
        let parent = family.parent.take();
        if let Some(parent) = parent {
            let WaitLinks { previous, next } = family.siblings.take().ok_or(INTERNAL)?;
            if let Some(previous) = previous {
                self.task(previous)?
                    .family
                    .siblings
                    .as_mut()
                    .ok_or(INTERNAL)?
                    .next = next;
            } else {
                self.task(parent)?.family.children = next;
            }
            if let Some(next) = next {
                self.task(next)?
                    .family
                    .siblings
                    .as_mut()
                    .ok_or(INTERNAL)?
                    .previous = previous;
            }
        }
        Ok(parent)
    }

    fn complete(&mut self, key: TaskKey, outcome: Completion) -> Result<(), Code> {
        let parent = self.task(key)?.family.parent;
        if let Some(parent) = parent {
            while let Some(child) = self.task(key)?.family.children {
                self.leave_parent(child)?;
                self.adopt(parent, child)?;
            }
        }
        self.leave_parent(key)?;
        let task = self.task(key)?;
        task.identity.settle();
        task.state = State::default();
        task.completion = Some(outcome);
        task.owner = None;
        mem::take(&mut task.waiters).wake_all(self)?;
        self.pending = self.pending.saturating_sub(1);
        Ok(())
    }

    fn first_unobserved(&self) -> Option<&str> {
        self.slots
            .iter()
            .filter_map(|slot| match &slot.task.as_ref()?.completion {
                Some(Completion::Crashed(crash)) if !crash.observed => Some(crash),
                _ => None,
            })
            .chain(self.first_dropped.as_ref())
            .min_by_key(|crash| crash.order)
            .and_then(|crash| crash.text.as_str())
    }

    fn stop(&mut self) {
        for slot in &mut self.slots {
            if let Some(task) = &mut slot.task {
                task.identity.settle();
                task.state = State::default();
                task.owner = None;
                task.completion = None;
                task.parked = None;
                task.host_outcome = None;
                task.net = None;
                task.channel = super::channel::ChannelWait::default();
            }
        }
        self.slots.truncate(1);
        self.first_dropped = None;
        while self.releases.pop().is_some() {}
    }
}

pub(super) fn timer_now_ms(host: &impl Host) -> u64 {
    host.now_ns() / NS_PER_MS
}

pub(super) fn timer_deadline(now_ms: u64, duration_ms: u64) -> u64 {
    now_ms.saturating_add(duration_ms).saturating_add(1)
}

impl Vm<'_> {
    fn waiting(&self) -> Status {
        Status::Waiting(Wait {
            until_ns: self.scheduler.timers.next_due_ns(),
            stdin: !self.scheduler.stdin.is_empty(),
            host: self.scheduler.host_waiting(),
            net: self.net.waiting(),
        })
    }

    fn fire_due_timers<H: Host>(&mut self, host: &H, sampled_ms: Option<u64>) -> Result<(), Code> {
        let Some(due) = self.scheduler.timers.next_due_ms() else {
            return Ok(());
        };
        let now_ms = sampled_ms.unwrap_or_else(|| timer_now_ms(host));
        if due > now_ms {
            return Ok(());
        }
        while let Some(key) = self
            .scheduler
            .timers
            .pop_due(&mut self.scheduler.slots, now_ms)
        {
            let task = self.scheduler.task(key)?;
            match task.parked.take().ok_or(INTERNAL)? {
                Parked::Sleep => {}
                Parked::Net => {
                    if let Some(wait) = &mut task.net {
                        wait.expire();
                    }
                }
                Parked::Channel => {
                    let channel = task.channel.channel.ok_or(INTERNAL)?;
                    let sending = task.channel.sending;
                    self.channels
                        .remove_waiter(&mut self.scheduler, channel, sending, key)?;
                }
                Parked::Await {
                    target,
                    timed: true,
                } => {
                    task.await_timed_out = true;
                    self.scheduler
                        .with_await_waiters(target, |waiters, scheduler| {
                            waiters.remove(scheduler, key)
                        })?;
                }
                Parked::Await { timed: false, .. } | Parked::Stdin | Parked::Host { .. } => {
                    return Err(INTERNAL);
                }
            }
            self.scheduler.enqueue(key)?;
        }
        Ok(())
    }

    fn await_task<H: Host>(
        &mut self,
        host: &H,
        start: usize,
        arity: usize,
        returns_result: bool,
        turn: &mut Turn,
    ) -> Result<Flow, Fault> {
        let target = self.register(0, start)?.task_key().ok_or(WRONG_TAG)?;
        let caller = self.scheduler.active_key()?;
        let timed = arity == 2;
        let timeout = if timed {
            let ms = self
                .register(0, start.saturating_add(1))?
                .as_int()
                .ok_or(WRONG_TAG)?;
            if ms <= 0 {
                self.note = Some("await timeout must be positive milliseconds".into());
                return Err(Fault {
                    code: Code::RuntimeInvalidDuration,
                    at: At::Offset(2),
                });
            }
            ms.unsigned_abs()
        } else {
            0
        };

        let timed_out = mem::take(&mut self.scheduler.task(caller)?.await_timed_out);
        let value = if !self.scheduler.task(target)?.identity.alive() {
            let result = self.await_completion(target, start, returns_result)?;
            if timed {
                self.await_variant(Some(result))?
            } else {
                result
            }
        } else if timed_out {
            self.await_variant(None)?
        } else {
            if !timed && self.scheduler.await_cycle(caller, target, turn)? {
                return Err(Code::RuntimeTaskAwaitCycle.into());
            }
            if timed {
                self.scheduler
                    .arm_timer(caller, timer_deadline(timer_now_ms(host), timeout) | 1)?;
            }
            self.scheduler
                .with_await_waiters(target, |waiters, scheduler| {
                    waiters.push_back(scheduler, caller)
                })?;
            self.scheduler.task(caller)?.parked = Some(Parked::Await { target, timed });
            return Ok(Flow::Park);
        };
        *self.register_mut(0, start)? = value;
        Ok(Flow::Next)
    }

    fn await_completion(
        &mut self,
        target: TaskKey,
        start: usize,
        returns_result: bool,
    ) -> Result<Value, Fault> {
        let (kind, message) = match self
            .scheduler
            .task(target)?
            .completion
            .as_mut()
            .ok_or(INTERNAL)?
        {
            Completion::Returned(Some(value)) => return Ok(value.clone()),
            Completion::Returned(None) => return Ok(self.register(0, start)?.clone()),
            Completion::Cancelled if !returns_result => {
                return Err(Code::RuntimeTaskCancelled.into());
            }
            Completion::Cancelled => (
                "task.cancelled",
                Value::try_string("task: cancelled").map_err(|_| Code::RuntimeHeapLimit)?,
            ),
            Completion::Crashed(crash) => {
                let fresh = !mem::replace(&mut crash.observed, true);
                let text = crash.text.clone();
                if fresh {
                    self.scheduler.unobserved = self.scheduler.unobserved.saturating_sub(1);
                }
                if !returns_result {
                    let text = text.as_str().ok_or(INTERNAL)?;
                    let mut note = String::new();
                    note.try_reserve_exact(text.len())
                        .map_err(|_| Code::RuntimeHeapLimit)?;
                    note.push_str(text);
                    self.note = Some(note.into());
                    return Err(Code::RuntimeTaskCrashed.into());
                }
                ("task.crashed", text)
            }
        };
        if let Some(kit) = &self.error_kit {
            Ok(kit.builtin_failure(kind, message, &self.call_place()?)?)
        } else {
            Value::try_result(false, message).map_err(|_| Code::RuntimeHeapLimit.into())
        }
    }

    fn cancel_tree(&mut self, root: TaskKey, turn: &mut Turn) -> Result<(), Code> {
        if root == MAIN || !self.scheduler.task(root)?.identity.alive() {
            return Ok(());
        }
        let mut key = root;
        loop {
            let mut child = self.scheduler.task(key)?.family.children;
            while let Some(candidate) = child {
                let task = self.scheduler.task(candidate)?;
                if !task.cancelled {
                    break;
                }
                child = task.family.siblings.and_then(|links| links.next);
            }
            if let Some(child) = child {
                key = child;
                continue;
            }
            let task = self.scheduler.task(key)?;
            let parent = task.family.parent;
            if !mem::replace(&mut task.cancelled, true) {
                turn.charge(1);
                if self.scheduler.active != Some(key) {
                    self.unlink_wait(key, turn)?;
                    self.settle_cancelled(key, false)?;
                }
            }
            if key == root {
                break;
            }
            key = parent.ok_or(INTERNAL)?;
        }
        Ok(())
    }

    fn unlink_wait(&mut self, key: TaskKey, turn: &mut Turn) -> Result<(), Code> {
        let task = self.scheduler.task(key)?;
        if let Some(ticket) = host_ticket(task) {
            let outcome = self.scheduler.task(key)?.host_outcome.take();
            super::host::report_cancel(
                self.on_cancel,
                ticket,
                outcome.map(|stored| stored.outcome),
            );
        }
        let task = self.scheduler.task(key)?;
        task.host_outcome = None;
        let parked = task.parked.take();
        if let Some(wait) = task.net.take() {
            self.net.cancel(&mut self.scheduler, key, wait)?;
        }
        self.scheduler.disarm(key);
        match parked {
            Some(Parked::Await { target, .. }) => {
                self.scheduler
                    .with_await_waiters(target, |queue, scheduler| queue.remove(scheduler, key))?;
            }
            Some(Parked::Stdin) | None => {
                self.scheduler
                    .with_run_queue(parked.is_some(), |queue, scheduler| {
                        queue.remove(scheduler, key)
                    })?;
            }
            Some(Parked::Sleep | Parked::Channel | Parked::Net | Parked::Host { .. }) => {}
        }
        self.channels.cancel_wait(
            &mut self.scheduler,
            key,
            matches!(parked, Some(Parked::Channel)),
            turn,
        )
    }

    fn settle_cancelled(&mut self, mut key: TaskKey, cascade: bool) -> Result<(), Code> {
        loop {
            let task = self.scheduler.task(key)?;
            if !task.cancelled || task.family.children.is_some() {
                return Ok(());
            }
            let parent = task.family.parent;
            self.net.close_owned(&mut self.scheduler, key)?;
            self.scheduler.complete(key, Completion::Cancelled)?;
            let Some(parent) = parent.filter(|_| cascade) else {
                return Ok(());
            };
            key = parent;
        }
    }

    pub(super) fn task_builtin<H: Host>(
        &mut self,
        host: &H,
        task: Task,
        start: usize,
        arity: usize,
        turn: &mut Turn,
    ) -> Result<Flow, Fault> {
        let active = self.scheduler.active.ok_or(INTERNAL)?;
        let value = match task {
            Task::Spawn => {
                let function = self.register(0, start)?.clone();
                let arg = if arity == 2 {
                    Some(self.register(0, start.saturating_add(1))?.clone())
                } else {
                    None
                };
                let span = self.reported(self.state.span, -1);
                let parent = mem::take(&mut self.state);
                let result = self.enter(&function, 0, 0, arity.saturating_sub(1), arg.as_slice());
                let mut child = mem::replace(&mut self.state, parent);
                child.stdin_seen = self.stdin.terminal_count();
                result?;
                child.spawn_span = Some(span);
                let handle = self.scheduler.insert(child)?;
                self.scheduler
                    .adopt(active, handle.task_key().ok_or(INTERNAL)?)?;
                handle
            }
            Task::Current => Value::task_ref(self.scheduler.task(active)?.identity.clone()),
            Task::Id | Task::Alive => {
                let identity = self.register(0, start)?.as_task_ref().ok_or(WRONG_TAG)?;
                if task == Task::Id {
                    Value::int(identity.id())
                } else {
                    Value::bool(identity.alive())
                }
            }
            Task::PendingCount => Value::int(self.scheduler.pending),
            Task::Await | Task::AwaitResult => {
                return self.await_task(host, start, arity, task == Task::AwaitResult, turn);
            }
            Task::Cancel => {
                let target = self.register(0, start)?.as_task_ref().ok_or(WRONG_TAG)?;
                if target.alive() {
                    self.cancel_tree(target.key(), turn)?;
                }
                if self.scheduler.task(active)?.cancelled {
                    return Ok(Flow::YieldTurn);
                }
                Value::void()
            }
            Task::Sleep => {
                let ms = self.register(0, start)?.as_int().ok_or(WRONG_TAG)?;
                if ms < 0 {
                    return Err(Fault {
                        code: Code::RuntimeInvalidDuration,
                        at: At::Offset(1),
                    });
                }
                *self.register_mut(0, start)? = Value::void();
                let Ok(ms) = u64::try_from(ms) else {
                    return Err(INTERNAL.into());
                };
                if ms == 0 {
                    return Ok(Flow::YieldTurn);
                }
                self.scheduler
                    .arm_timer(active, timer_deadline(timer_now_ms(host), ms))?;
                self.scheduler.task(active)?.parked = Some(Parked::Sleep);
                return Ok(Flow::Sleep);
            }
        };
        *self.register_mut(0, start)? = value;
        Ok(Flow::Next)
    }

    pub(super) fn run_scheduled<H: Host>(
        &mut self,
        host: &mut H,
        budget: u32,
    ) -> Result<Status, Diagnostic> {
        if self.scheduler.active.is_none() {
            if !self.scheduler.stdin.is_empty() && self.stdin.poll(host).map_err(Diagnostic::new)? {
                self.scheduler
                    .with_run_queue(true, WaitQueue::wake_all)
                    .map_err(Diagnostic::new)?;
            }
            self.net
                .poll(&mut self.scheduler)
                .map_err(Diagnostic::new)?;
            if self.scheduler.ready.is_empty() {
                self.fire_due_timers(host, None).map_err(Diagnostic::new)?;
            }
            let Some(key) = self
                .scheduler
                .with_run_queue(false, WaitQueue::pop_front)
                .map_err(Diagnostic::new)?
            else {
                self.scheduler
                    .start_pending_channel_timer(host)
                    .map_err(Diagnostic::new)?;
                return Ok(self.waiting());
            };
            self.state = mem::take(&mut self.scheduler.task(key).map_err(Diagnostic::new)?.state);
            self.scheduler.active = Some(key);
            self.scheduler.remaining = TURN_STEPS;
        }
        let key = self.scheduler.active.ok_or(Diagnostic::new(INTERNAL))?;
        let limit = budget.min(self.scheduler.remaining);
        let mut turn = super::Turn {
            budget: limit,
            used: 0,
        };
        let outcome = self.turn(host, &mut turn);
        let cancelled = self.scheduler.task(key).map_err(Diagnostic::new)?.cancelled;
        let flow = match outcome {
            Err(d)
                if key == MAIN
                    || matches!(
                        d.code,
                        Code::RuntimeHeapLimit | Code::RuntimeInternal | Code::RuntimeStepLimit
                    ) =>
            {
                return Err(d);
            }
            _ if cancelled => {
                self.state = State::default();
                self.settle_cancelled(key, true).map_err(Diagnostic::new)?;
                Flow::Next
            }
            Err(d) => {
                self.crash_task(host, key, d, &mut turn)
                    .map_err(Diagnostic::new)?;
                Flow::Next
            }
            Ok(flow) => flow,
        };
        self.scheduler.remaining = self.scheduler.remaining.saturating_sub(turn.used);
        match flow {
            Flow::Exit(code) => return Ok(Status::Finished(Exit::Code(code))),
            Flow::Done if key == MAIN => {
                let code = if let Some(first) = self.scheduler.first_unobserved() {
                    let summary = self
                        .unobserved_summary(self.scheduler.unobserved, first)
                        .map_err(Diagnostic::new)?;
                    if self.defer_task_summary {
                        self.task_summary = Some(summary);
                    } else {
                        host.write_notice(summary.as_bytes());
                    }
                    1
                } else {
                    0
                };
                return Ok(Status::Finished(Exit::Code(code)));
            }
            Flow::Yield if self.scheduler.remaining != 0 => return Ok(Status::Yielded),
            Flow::Done => {
                let result = self.state.result.take().ok_or(Diagnostic::new(INTERNAL))?;
                self.state = State::default();
                self.net
                    .close_owned(&mut self.scheduler, key)
                    .map_err(Diagnostic::new)?;
                self.scheduler
                    .complete(
                        key,
                        Completion::Returned((result.task_key() != Some(key)).then_some(result)),
                    )
                    .map_err(Diagnostic::new)?;
            }
            Flow::Yield | Flow::YieldTurn | Flow::Park | Flow::Wait | Flow::Sleep => {
                self.scheduler.task(key).map_err(Diagnostic::new)?.state =
                    mem::take(&mut self.state);
                if matches!(flow, Flow::Yield | Flow::YieldTurn) {
                    self.scheduler.enqueue(key).map_err(Diagnostic::new)?;
                } else if matches!(flow, Flow::Wait) {
                    self.scheduler.task(key).map_err(Diagnostic::new)?.parked = Some(Parked::Stdin);
                    self.scheduler
                        .with_run_queue(true, |queue, scheduler| queue.push_back(scheduler, key))
                        .map_err(Diagnostic::new)?;
                }
            }
            Flow::Next => {}
        }
        self.scheduler.active = None;
        self.scheduler.reclaim().map_err(Diagnostic::new)?;
        self.channels.reclaim().map_err(Diagnostic::new)?;
        self.resources.reclaim().map_err(Diagnostic::new)?;
        let sampled_ms = if self
            .scheduler
            .pending_channel_timer
            .is_some_and(|(task, _)| task != key)
        {
            self.scheduler
                .start_pending_channel_timer(host)
                .map_err(Diagnostic::new)?
        } else {
            None
        };
        self.fire_due_timers(host, sampled_ms)
            .map_err(Diagnostic::new)?;
        if self.scheduler.ready.is_empty() && matches!(flow, Flow::Wait | Flow::Park | Flow::Sleep)
        {
            self.scheduler
                .start_pending_channel_timer(host)
                .map_err(Diagnostic::new)?;
            return Ok(self.waiting());
        }
        Ok(Status::Yielded)
    }

    fn crash_task(
        &mut self,
        host: &mut impl Host,
        key: TaskKey,
        diagnostic: Diagnostic,
        turn: &mut Turn,
    ) -> Result<(), Code> {
        let text = self.crash_text(&diagnostic)?;
        self.report_worker_crash(host, &diagnostic)?;
        self.note = None;
        self.state = State::default();
        while let Some(child) = self.scheduler.task(key)?.family.children {
            self.cancel_tree(child, turn)?;
        }
        self.net.close_owned(&mut self.scheduler, key)?;
        self.scheduler.crash_order = self.scheduler.crash_order.saturating_add(1);
        self.scheduler.unobserved = self.scheduler.unobserved.saturating_add(1);
        self.scheduler.complete(
            key,
            Completion::Crashed(Crash {
                order: self.scheduler.crash_order,
                text,
                observed: false,
            }),
        )
    }

    /// Ends the run: cancels host waits and releases every resource
    /// still held, except one returned as the program result. Frames and
    /// native spans stay for the failure report.
    pub(super) fn stop_tasks(&mut self) {
        let on_cancel = self.on_cancel;
        for (ticket, outcome) in self.scheduler.take_host_waits() {
            super::host::report_cancel(on_cancel, ticket, outcome);
        }
        self.state.registers.clear();
        for active in &mut self.state.natives {
            active.release();
        }
        for global in &mut self.globals {
            *global = Value::void();
        }
        self.scheduler.stop();
        self.net.stop();
        self.channels.stop();
        let _ = self.resources.reclaim();
        self.resources.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(clippy::unwrap_used)]
    fn recycled_key_is_rejected() {
        let mut scheduler = Scheduler::new().unwrap();
        let handle = scheduler.insert(State::default()).unwrap();
        let stale = handle.task_key().unwrap();
        scheduler
            .with_run_queue(false, WaitQueue::pop_front)
            .unwrap();
        drop(handle);
        scheduler
            .complete(stale, Completion::Returned(Some(Value::void())))
            .unwrap();
        scheduler.reclaim().unwrap();
        let later = scheduler.insert(State::default()).unwrap();
        assert_eq!(later.task_key().unwrap().index, stale.index);
        assert!(matches!(scheduler.task(stale), Err(Code::RuntimeInternal)));
    }
}
