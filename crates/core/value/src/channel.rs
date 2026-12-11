use alloc::collections::TryReserveError;
use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::RefCell;

use crate::value::{Repr, Value, try_rc};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChannelKey {
    pub index: usize,
    pub generation: u64,
}

#[derive(Debug, Clone)]
pub struct ChannelReleases(Rc<RefCell<Releases>>);

#[derive(Debug, Default)]
struct Releases {
    keys: Vec<ChannelKey>,
    tokens: usize,
}

impl ChannelReleases {
    pub fn try_new() -> Result<Self, TryReserveError> {
        Ok(Self(try_rc(RefCell::new(Releases::default()))?))
    }

    pub fn pop(&self) -> Option<ChannelKey> {
        self.0.borrow_mut().keys.pop()
    }
}

#[derive(Debug)]
pub(crate) struct Token {
    key: ChannelKey,
    releases: Option<ChannelReleases>,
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
    pub fn try_channel(
        key: ChannelKey,
        releases: &ChannelReleases,
    ) -> Result<Self, TryReserveError> {
        let mut token = try_rc(Token {
            key,
            releases: None,
        })?;
        if let Some(token) = Rc::get_mut(&mut token) {
            let mut queue = releases.0.borrow_mut();
            let tokens = queue.tokens.saturating_add(1);
            queue.keys.try_reserve(tokens)?;
            queue.tokens = tokens;
            token.releases = Some(releases.clone());
        }
        Ok(Self(Repr::Channel(token)))
    }

    pub fn channel_key(&self) -> Option<ChannelKey> {
        match &self.0 {
            Repr::Channel(token) => Some(token.key),
            _ => None,
        }
    }
}
