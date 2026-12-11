#![allow(
    clippy::disallowed_types,
    reason = "both queues reserve one position per task slot"
)]

use alloc::collections::VecDeque;
use alloc::vec::Vec;
use core::mem;

use micro_builtins::Task;
use micro_diag::{Code, Diagnostic};
use micro_format::LoadError;
use micro_ports::Host;
use micro_value::{TaskKey, TaskRef, TaskReleases, Value};

use super::{At, Fault, Flow, Frame, INTERNAL, TURN_STEPS, Turn, Vm, WRONG_TAG, native};
use crate::run::{Exit, Status, Wait};

const NS_PER_MS: u64 = 1_000_000;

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
    pub(super) stdin_seen: u64,
    pub(super) result: Option<Value>,
}

#[derive(Clone, Copy)]
enum Parked {
    Await { target: TaskKey, timed: bool },
    Channel,
    Sleep,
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
            scheduler.wake(key);
        }
        Ok(())
    }
}

pub(super) struct TaskSlot {
    identity: TaskRef,
    owner: Option<Value>,
    state: State,
    waiters: WaitQueue,
    wait_links: Option<WaitLinks>,
    parked: Option<Parked>,
    timer_index: Option<usize>,
    await_timed_out: bool,
    pub(super) channel: super::channel::ChannelWait,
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
        self.next_due_ms().map(|ms| ms.saturating_mul(NS_PER_MS))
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
    ready: VecDeque<TaskKey>,
    stdin: VecDeque<TaskKey>,
    timers: Timers,
    pending_channel_timer: Option<(TaskKey, u64)>,
    releases: TaskReleases,
    active: Option<TaskKey>,
    remaining: u32,
    last_id: i64,
    pending: i64,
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
                state: State::default(),
                waiters: WaitQueue::default(),
                wait_links: None,
                parked: None,
                timer_index: None,
                await_timed_out: false,
                channel: super::channel::ChannelWait::default(),
            }),
        });
        let mut ready = VecDeque::new();
        let mut stdin = VecDeque::new();
        ready.try_reserve(1).map_err(|_| LoadError::TooMuchMemory)?;
        stdin.try_reserve(1).map_err(|_| LoadError::TooMuchMemory)?;
        Ok(Self {
            slots,
            free: Vec::new(),
            ready,
            stdin,
            timers: Timers::default(),
            pending_channel_timer: None,
            releases,
            active: Some(MAIN),
            remaining: TURN_STEPS,
            last_id: 1,
            pending: 0,
        })
    }

    pub(super) fn active_key(&self) -> Result<TaskKey, Code> {
        self.active.ok_or(INTERNAL)
    }

    pub(super) fn task(&mut self, key: TaskKey) -> Result<&mut TaskSlot, Code> {
        slot_task(&mut self.slots, key).ok_or(INTERNAL)
    }

    #[allow(
        clippy::disallowed_methods,
        reason = "the ready queue reserves one position per task slot"
    )]
    pub(super) fn wake(&mut self, key: TaskKey) {
        let Ok(task) = self.task(key) else {
            return;
        };
        if task.parked.take().is_none() {
            return;
        }
        if let Some(index) = task.timer_index {
            self.timers.remove(&mut self.slots, index);
        } else if self
            .pending_channel_timer
            .is_some_and(|(task, _)| task == key)
        {
            self.pending_channel_timer = None;
        }
        self.ready.push_back(key);
    }

    fn arm_timer(&mut self, key: TaskKey, deadline_ms: u64) -> Result<(), Code> {
        self.timers.arm(
            &mut self.slots,
            key,
            deadline_ms.min(i64::MAX.unsigned_abs() / NS_PER_MS),
        )
    }

    fn start_pending_channel_timer(&mut self, host: &impl Host) -> Result<Option<u64>, Code> {
        let Some((key, timeout_ms)) = self.pending_channel_timer.take() else {
            return Ok(None);
        };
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
            self.ready
                .try_reserve(n.saturating_sub(self.ready.len()))
                .map_err(|_| Code::RuntimeHeapLimit)?;
            self.stdin
                .try_reserve(n.saturating_sub(self.stdin.len()))
                .map_err(|_| Code::RuntimeHeapLimit)?;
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
                state,
                waiters: WaitQueue::default(),
                wait_links: None,
                parked: None,
                timer_index: None,
                await_timed_out: false,
                channel: super::channel::ChannelWait::default(),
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
        self.ready.push_back(key);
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
            slot.task = None;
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

    fn complete(&mut self, key: TaskKey, result: Value) -> Result<(), Code> {
        let task = self.task(key)?;
        task.identity.settle();
        task.state.result = (result.task_key() != Some(key)).then_some(result);
        task.owner = None;
        mem::take(&mut task.waiters).wake_all(self)?;
        self.pending = self.pending.saturating_sub(1);
        Ok(())
    }

    fn stop(&mut self) {
        for slot in &self.slots {
            if let Some(task) = &slot.task {
                task.identity.settle();
            }
        }
        self.slots.truncate(1);
        while self.releases.pop().is_some() {}
    }
}

fn timer_now_ms(host: &impl Host) -> u64 {
    host.now_ns() / NS_PER_MS
}

fn timer_deadline(now_ms: u64, duration_ms: u64) -> u64 {
    now_ms.saturating_add(duration_ms).saturating_add(1)
}

impl Vm<'_> {
    #[allow(
        clippy::disallowed_methods,
        reason = "the ready queue reserves one position per task slot"
    )]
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
                Parked::Await { timed: false, .. } => return Err(INTERNAL),
            }
            self.scheduler.ready.push_back(key);
        }
        Ok(())
    }

    fn await_task<H: Host>(
        &mut self,
        host: &H,
        start: usize,
        arity: usize,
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
        let slot = self.scheduler.task(target)?;
        let value = if !slot.identity.alive() {
            let result = match &slot.state.result {
                Some(result) => result.clone(),
                None => self.register(0, start)?.clone(),
            };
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
                let parent = mem::take(&mut self.state);
                let result = self.enter(&function, 0, 0, arity.saturating_sub(1), arg.as_slice());
                let mut child = mem::replace(&mut self.state, parent);
                child.stdin_seen = self.stdin.terminal_count();
                result?;
                self.scheduler.insert(child)?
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
            Task::Await => return self.await_task(host, start, arity, turn),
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
                self.scheduler.ready.append(&mut self.scheduler.stdin);
            }
            if self.scheduler.ready.is_empty() {
                self.fire_due_timers(host, None).map_err(Diagnostic::new)?;
            }
            let Some(key) = self.scheduler.ready.pop_front() else {
                self.scheduler
                    .start_pending_channel_timer(host)
                    .map_err(Diagnostic::new)?;
                return Ok(Status::Waiting(Wait {
                    until_ns: self.scheduler.timers.next_due_ns(),
                    stdin: !self.scheduler.stdin.is_empty(),
                }));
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
        let flow = self.turn(host, &mut turn)?;
        self.scheduler.remaining = self.scheduler.remaining.saturating_sub(turn.used);
        match flow {
            Flow::Exit(code) => return Ok(Status::Finished(Exit::Code(code))),
            Flow::Done if key == MAIN => return Ok(Status::Finished(Exit::Code(0))),
            Flow::Yield if self.scheduler.remaining != 0 => return Ok(Status::Yielded),
            Flow::Done => {
                let result = self.state.result.take().ok_or(Diagnostic::new(INTERNAL))?;
                self.state = State::default();
                self.scheduler
                    .complete(key, result)
                    .map_err(Diagnostic::new)?;
            }
            Flow::Yield | Flow::YieldTurn | Flow::Park | Flow::Wait | Flow::Sleep => {
                self.scheduler.task(key).map_err(Diagnostic::new)?.state =
                    mem::take(&mut self.state);
                if matches!(flow, Flow::Yield | Flow::YieldTurn) {
                    self.scheduler.ready.push_back(key);
                } else if matches!(flow, Flow::Wait) {
                    self.scheduler.stdin.push_back(key);
                }
            }
            Flow::Next => return Err(Diagnostic::new(INTERNAL)),
        }
        self.scheduler.active = None;
        self.scheduler.reclaim().map_err(Diagnostic::new)?;
        self.channels.reclaim().map_err(Diagnostic::new)?;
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
            return Ok(Status::Waiting(Wait {
                until_ns: self.scheduler.timers.next_due_ns(),
                stdin: !self.scheduler.stdin.is_empty(),
            }));
        }
        Ok(Status::Yielded)
    }

    pub(super) fn stop_tasks(&mut self) {
        self.scheduler.stop();
        self.channels.stop();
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
        scheduler.ready.pop_front();
        drop(handle);
        scheduler.complete(stale, Value::void()).unwrap();
        scheduler.reclaim().unwrap();
        let later = scheduler.insert(State::default()).unwrap();
        assert_eq!(later.task_key().unwrap().index, stale.index);
        assert!(matches!(scheduler.task(stale), Err(Code::RuntimeInternal)));
    }
}
