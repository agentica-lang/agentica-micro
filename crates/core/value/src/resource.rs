use alloc::collections::TryReserveError;
use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::RefCell;

use crate::value::{Repr, Value, try_rc};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResourceKey {
    pub index: usize,
    pub generation: u64,
}

#[derive(Debug, Clone)]
pub struct ResourceReleases(Rc<RefCell<Releases>>);

#[derive(Debug, Default)]
struct Releases {
    keys: Vec<ResourceKey>,
    tokens: usize,
}

impl ResourceReleases {
    pub fn try_new() -> Result<Self, TryReserveError> {
        Ok(Self(try_rc(RefCell::new(Releases::default()))?))
    }

    pub fn pop(&self) -> Option<ResourceKey> {
        self.0.borrow_mut().keys.pop()
    }
}

#[derive(Debug)]
pub(crate) struct Token {
    key: ResourceKey,
    name: &'static str,
    releases: Option<ResourceReleases>,
}

impl Token {
    pub(crate) fn key(&self) -> ResourceKey {
        self.key
    }

    pub(crate) fn name(&self) -> &'static str {
        self.name
    }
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
            queue.keys.push(self.key);
        }
    }
}

impl Value {
    pub fn try_resource(
        key: ResourceKey,
        name: &'static str,
        releases: &ResourceReleases,
    ) -> Result<Self, TryReserveError> {
        let mut token = try_rc(Token {
            key,
            name,
            releases: None,
        })?;
        if let Some(token) = Rc::get_mut(&mut token) {
            let mut queue = releases.0.borrow_mut();
            let tokens = queue.tokens.saturating_add(1);
            queue.keys.try_reserve(tokens)?;
            queue.tokens = tokens;
            token.releases = Some(releases.clone());
        }
        Ok(Self(Repr::Resource(token)))
    }

    /// A handle whose drop tells no table: the VM ends its resource itself.
    pub fn try_handle(key: ResourceKey, name: &'static str) -> Result<Self, TryReserveError> {
        let releases = None;
        Ok(Self(Repr::Resource(try_rc(Token {
            key,
            name,
            releases,
        })?)))
    }

    pub fn resource_key(&self) -> Option<ResourceKey> {
        match &self.0 {
            Repr::Resource(token) => Some(token.key()),
            _ => None,
        }
    }

    pub fn resource_name(&self) -> Option<&'static str> {
        match &self.0 {
            Repr::Resource(token) => Some(token.name()),
            _ => None,
        }
    }
}
