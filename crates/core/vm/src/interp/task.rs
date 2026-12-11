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

use super::{Fault, Flow, Frame, INTERNAL, TURN_STEPS, Vm, WRONG_TAG, native};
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

struct TaskSlot {
    identity: TaskRef,
    owner: Option<Value>,
    state: State,
    waiters: Vec<TaskKey>,
}

struct Slot {
    generation: u64,
    task: Option<TaskSlot>,
}

pub(super) struct Scheduler {
    slots: Vec<Slot>,
    free: Vec<usize>,
    ready: VecDeque<TaskKey>,
    stdin: VecDeque<TaskKey>,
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
            releases,
            active: Some(MAIN),
            remaining: TURN_STEPS,
            last_id: 1,
            pending: 0,
        })
    }

    fn task(&mut self, key: TaskKey) -> Result<&mut TaskSlot, Code> {
        self.slots
            .get_mut(key.index)
            .filter(|slot| slot.generation == key.generation)
            .and_then(|slot| slot.task.as_mut())
            .ok_or(INTERNAL)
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
    pub(super) fn task_builtin(
        &mut self,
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
            let Some(key) = self.scheduler.ready.pop_front() else {
                return Ok(Status::Waiting(Wait {
                    until_ns: None,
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
            Flow::Yield | Flow::Park | Flow::Wait => {
                self.scheduler.task(key).map_err(Diagnostic::new)?.state =
                    mem::take(&mut self.state);
                if matches!(flow, Flow::Yield) {
                    self.scheduler.ready.push_back(key);
                } else if matches!(flow, Flow::Wait) {
                    self.scheduler.stdin.push_back(key);
                }
            }
            Flow::Next => return Err(Diagnostic::new(INTERNAL)),
        }
        self.scheduler.active = None;
        self.scheduler.reclaim().map_err(Diagnostic::new)?;
        if self.scheduler.ready.is_empty() && matches!(flow, Flow::Wait) {
            return Ok(Status::Waiting(Wait {
                until_ns: None,
                stdin: true,
            }));
        }
        Ok(Status::Yielded)
    }

    pub(super) fn stop_tasks(&mut self) {
        self.scheduler.stop();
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
