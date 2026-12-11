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

use super::{At, Fault, Flow, Frame, INTERNAL, TURN_STEPS, Vm, WRONG_TAG, native};
use crate::run::{Exit, Status, Wait};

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

pub(super) struct TaskSlot {
    identity: TaskRef,
    owner: Option<Value>,
    state: State,
    waiters: Vec<TaskKey>,
    pub(super) channel: super::channel::ChannelWait,
}

struct Slot {
    generation: u64,
    task: Option<TaskSlot>,
}

#[derive(Clone, Copy)]
struct Timer {
    deadline_ns: u64,
    seq: u64,
    task: TaskKey,
}

impl Timer {
    fn before(self, other: Self) -> bool {
        (self.deadline_ns, self.seq) < (other.deadline_ns, other.seq)
    }
}

#[derive(Default)]
struct Timers {
    heap: Vec<Timer>,
    seq: u64,
}

impl Timers {
    fn next_due(&self) -> Option<u64> {
        self.heap.first().map(|timer| timer.deadline_ns)
    }

    #[allow(
        clippy::disallowed_methods,
        reason = "timer slot is reserved before push"
    )]
    fn arm(&mut self, task: TaskKey, deadline_ns: u64) -> Result<(), Code> {
        self.seq = self.seq.checked_add(1).ok_or(INTERNAL)?;
        self.heap
            .try_reserve(1)
            .map_err(|_| Code::RuntimeHeapLimit)?;
        self.heap.push(Timer {
            deadline_ns,
            seq: self.seq,
            task,
        });
        self.sift_up(self.heap.len().saturating_sub(1));
        Ok(())
    }

    fn pop_due(&mut self, now_ns: u64) -> Option<TaskKey> {
        let first = self.heap.first()?;
        if first.deadline_ns > now_ns {
            return None;
        }
        let task = self.heap.swap_remove(0).task;
        if !self.heap.is_empty() {
            self.sift_down(0);
        }
        Some(task)
    }

    fn sift_up(&mut self, mut index: usize) {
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
            self.heap.swap(index, parent);
            index = parent;
        }
    }

    fn sift_down(&mut self, mut index: usize) {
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
            self.heap.swap(index, best);
            index = best;
        }
    }
}

pub(super) struct Scheduler {
    slots: Vec<Slot>,
    free: Vec<usize>,
    ready: VecDeque<TaskKey>,
    stdin: VecDeque<TaskKey>,
    timers: Timers,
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
                waiters: Vec::new(),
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
        self.slots
            .get_mut(key.index)
            .filter(|slot| slot.generation == key.generation)
            .and_then(|slot| slot.task.as_mut())
            .ok_or(INTERNAL)
    }

    pub(super) fn is_waiting(&self, key: TaskKey) -> bool {
        self.slots
            .get(key.index)
            .filter(|slot| slot.generation == key.generation)
            .and_then(|slot| slot.task.as_ref())
            .is_some_and(|task| task.identity.alive())
    }

    #[allow(
        clippy::disallowed_methods,
        reason = "the ready queue reserves one position per task slot"
    )]
    pub(super) fn wake(&mut self, key: TaskKey) {
        if self.is_waiting(key) {
            self.ready.push_back(key);
        }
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
                waiters: Vec::new(),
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

    #[allow(
        clippy::disallowed_methods,
        reason = "the ready queue reserves one position per task slot"
    )]
    fn complete(&mut self, key: TaskKey, result: Value) -> Result<(), Code> {
        let task = self.task(key)?;
        task.identity.settle();
        task.state.result = (result.task_key() != Some(key)).then_some(result);
        task.owner = None;
        let waiters = mem::take(&mut task.waiters);
        self.ready.extend(waiters);
        self.pending = self.pending.saturating_sub(1);
        Ok(())
    }

    #[allow(
        clippy::disallowed_methods,
        reason = "the ready queue reserves one position per task slot"
    )]
    fn fire_due_timers<H: Host>(&mut self, host: &H) {
        if let Some(due) = self.timers.next_due() {
            let now_ns = host.now_ns();
            if due <= now_ns {
                while let Some(task) = self.timers.pop_due(now_ns) {
                    self.ready.push_back(task);
                }
            }
        }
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

impl Vm<'_> {
    pub(super) fn task_builtin<H: Host>(
        &mut self,
        host: &H,
        task: Task,
        start: usize,
        arity: usize,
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
            Task::Await => {
                let key = self.register(0, start)?.task_key().ok_or(WRONG_TAG)?;
                let target = self.scheduler.task(key)?;
                if target.identity.alive() {
                    target
                        .waiters
                        .try_reserve(1)
                        .map_err(|_| Code::RuntimeHeapLimit)?;
                    #[allow(clippy::disallowed_methods, reason = "the waiter slot was reserved")]
                    target.waiters.push(active);
                    return Ok(Flow::Park);
                }
                match &target.state.result {
                    Some(result) => result.clone(),
                    None => self.register(0, start)?.clone(),
                }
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
                let deadline_ns = host
                    .now_ns()
                    .saturating_add(ms.saturating_mul(1_000_000))
                    .min(i64::MAX.unsigned_abs());
                self.scheduler.timers.arm(active, deadline_ns)?;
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
            self.scheduler.fire_due_timers(host);
            let Some(key) = self.scheduler.ready.pop_front() else {
                return Ok(Status::Waiting(Wait {
                    until_ns: self.scheduler.timers.next_due(),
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
        self.scheduler.fire_due_timers(host);
        if self.scheduler.ready.is_empty() && matches!(flow, Flow::Wait | Flow::Park | Flow::Sleep)
        {
            return Ok(Status::Waiting(Wait {
                until_ns: self.scheduler.timers.next_due(),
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
