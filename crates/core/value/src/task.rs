use alloc::collections::TryReserveError;
use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};

use crate::value::{Repr, Value, try_rc};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaskKey {
    pub index: usize,
    pub generation: u64,
}

#[derive(Debug, Clone)]
pub struct TaskRef(Rc<Identity>);

#[derive(Debug)]
struct Identity {
    key: TaskKey,
    id: i64,
    alive: Cell<bool>,
}

impl TaskRef {
    pub fn try_new(key: TaskKey, id: i64) -> Result<Self, TryReserveError> {
        Ok(Self(try_rc(Identity {
            key,
            id,
            alive: Cell::new(true),
        })?))
    }

    pub fn key(&self) -> TaskKey {
        self.0.key
    }

    pub fn id(&self) -> i64 {
        self.0.id
    }

    pub fn alive(&self) -> bool {
        self.0.alive.get()
    }

    pub fn settle(&self) {
        self.0.alive.set(false);
    }
}

#[derive(Debug, Clone)]
pub struct TaskReleases(Rc<RefCell<Releases>>);

#[derive(Debug, Default)]
struct Releases {
    keys: Vec<TaskKey>,
    tokens: usize,
}

impl TaskReleases {
    pub fn try_new() -> Result<Self, TryReserveError> {
        Ok(Self(try_rc(RefCell::new(Releases::default()))?))
    }

    pub fn pop(&self) -> Option<TaskKey> {
        self.0.borrow_mut().keys.pop()
    }
}

#[derive(Debug)]
pub(crate) struct Token {
    identity: TaskRef,
    releases: Option<TaskReleases>,
}

impl Drop for Token {
    #[allow(
        clippy::disallowed_methods,
        reason = "one release slot is reserved per live token"
    )]
    fn drop(&mut self) {
        if let Some(releases) = &self.releases {
            let mut queue = releases.0.borrow_mut();
            queue.tokens = queue.tokens.saturating_sub(1);
            queue.keys.push(self.identity.0.key);
        }
    }
}

impl Value {
    pub fn task_ref(identity: TaskRef) -> Self {
        Self(Repr::TaskRef(identity))
    }

    pub fn try_task(identity: TaskRef, releases: &TaskReleases) -> Result<Self, TryReserveError> {
        let mut token = try_rc(Token {
            identity,
            releases: None,
        })?;
        if let Some(token) = Rc::get_mut(&mut token) {
            let mut queue = releases.0.borrow_mut();
            let tokens = queue.tokens.saturating_add(1);
            queue.keys.try_reserve(tokens)?;
            queue.tokens = tokens;
            token.releases = Some(releases.clone());
        }
        Ok(Self(Repr::Task(token)))
    }

    pub fn as_task_ref(&self) -> Option<&TaskRef> {
        match &self.0 {
            Repr::TaskRef(identity) => Some(identity),
            Repr::Task(token) => Some(&token.identity),
            _ => None,
        }
    }

    pub fn task_key(&self) -> Option<TaskKey> {
        match &self.0 {
            Repr::Task(token) => Some(token.identity.0.key),
            _ => None,
        }
    }
}
