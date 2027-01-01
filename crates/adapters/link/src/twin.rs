//! A pipe for two VMs with no memory in common: each has its own copy of it,
//! and tells the other one what it did there.

use alloc::collections::TryReserveError;
use alloc::rc::Rc;
use core::cell::RefCell;

use crate::{End, Line, Pipe, Side};

/// What a VM did to its copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Told {
    /// A message, with its bytes. It takes room here until `Took` comes back.
    Put,
    /// The next message of the other VM is gone.
    Took,
    Close,
    /// With the words of a crash.
    End(End),
}

impl Told {
    /// Each one at its number, for a target that sends numbers.
    pub const ALL: [Self; 6] = [
        Self::Put,
        Self::Took,
        Self::Close,
        Self::End(End::Closed),
        Self::End(End::Ended),
        Self::End(End::Crashed),
    ];
}

/// The way to the other VM. What it is given comes out of `Twin::hear` there,
/// all of it and in the same order, at any later time and never inside `tell`.
pub trait Post {
    /// The bytes come in two parts, as the ring has them.
    fn tell(&self, told: Told, bytes: [&[u8]; 2]);
}

/// The copy of one VM. What is on its way stays within the room, as only the
/// other VM can say that a message is gone.
pub struct Twin<P> {
    pipe: RefCell<Pipe>,
    side: Side,
    post: P,
}

impl<P: Post> Twin<P> {
    pub fn new(room: usize, side: Side, post: P) -> Result<Self, TryReserveError> {
        Ok(Self {
            pipe: RefCell::new(Pipe::new(room)?),
            side,
            post,
        })
    }

    /// Does what the other VM did. `true` is news for this one.
    pub fn hear(&self, told: Told, bytes: &[u8]) -> bool {
        let mut pipe = self.pipe.borrow_mut();
        let other = self.side.other();
        match told {
            Told::Put => pipe.put(other, bytes).1,
            Told::Took => pipe.skip(other),
            Told::Close => pipe.close(other),
            Told::End(end) => {
                let reason = core::str::from_utf8(bytes).unwrap_or_default();
                pipe.leave(other, end, reason)
            }
        }
    }
}

impl<P: Post> Line for Rc<Twin<P>> {
    fn change<R>(&self, change: impl FnOnce(&mut Pipe, Side) -> (R, bool)) -> R {
        let mut pipe = self.pipe.borrow_mut();
        let before = pipe.mark(self.side);
        // The other VM finds its own news when it hears of the change.
        let (result, _) = change(&mut pipe, self.side);
        if let Some((told, bytes)) = pipe.since(self.side, &before) {
            self.post.tell(told, bytes);
        }
        result
    }
}
