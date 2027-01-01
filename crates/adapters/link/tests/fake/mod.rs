#![allow(dead_code, reason = "no test crate uses all of it")]

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::vec::Vec;

use micro_link::{Line, Pipe, Post, Side, Told, Twin};
use micro_testkit::Counting;

#[global_allocator]
static COUNTING: Counting = Counting;

/// The news of each side, by `Side`.
pub type News = Rc<[Cell<bool>; 2]>;

/// How two ends are tied: one pipe, or a copy each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tie {
    Shared,
    Twins,
}

pub const TIES: [Tie; 2] = [Tie::Shared, Tie::Twins];

type Letters = Rc<RefCell<VecDeque<(usize, Vec<u8>)>>>;

/// Keeps what it is given until `Mail::deliver`.
pub struct Outbox(Letters);

impl Post for Outbox {
    fn tell(&self, told: Told, bytes: [&[u8]; 2]) {
        self.0
            .borrow_mut()
            .push_back((told.number(), bytes.concat()));
    }
}

/// What is on its way between two copies: for each side, by `Side`, the
/// letters and who hears them. Nothing with one pipe.
#[derive(Default)]
pub struct Mail {
    ways: Vec<(Letters, Rc<Twin<Outbox>>)>,
    pub news: News,
}

impl Mail {
    /// Gives `side` the next letter that waits for it.
    pub fn deliver(&self, side: usize) -> bool {
        let Some((letters, twin)) = self.ways.get(side) else {
            return false;
        };
        let Some((told, bytes)) = letters.borrow_mut().pop_front() else {
            return false;
        };
        if twin.hear(Told::ALL[told], &bytes) {
            self.news[side].set(true);
        }
        true
    }

    /// Gives both sides all of it, and says whether there was any.
    pub fn deliver_all(&self) -> bool {
        let mut any = false;
        while self.deliver(0) || self.deliver(1) {
            any = true;
        }
        any
    }

    pub fn waiting(&self, side: usize) -> Vec<Told> {
        let (letters, _) = &self.ways[side];
        letters
            .borrow()
            .iter()
            .map(|(told, _)| Told::ALL[*told])
            .collect()
    }
}

/// An end of a pipe on one thread. It holds its user to the contract of
/// `Line`: no `change` inside another, and no memory asked for or freed there.
pub enum FakeLine {
    Shared {
        pipe: Rc<RefCell<Pipe>>,
        news: News,
        side: Side,
    },
    Twin(Rc<Twin<Outbox>>),
}

impl FakeLine {
    pub fn pair(room: usize) -> ([Self; 2], News) {
        let (ends, mail) = Self::tied(Tie::Shared, room);
        (ends, mail.news)
    }

    pub fn tied(tie: Tie, room: usize) -> ([Self; 2], Mail) {
        let mut mail = Mail::default();
        let sides = [Side::Parent, Side::Child];
        if tie == Tie::Shared {
            let pipe = Rc::new(RefCell::new(Pipe::new(room).unwrap()));
            let ends = sides.map(|side| Self::Shared {
                pipe: pipe.clone(),
                news: mail.news.clone(),
                side,
            });
            return (ends, mail);
        }
        let letters = [Letters::default(), Letters::default()];
        let ends = sides.map(|side| {
            let post = Outbox(letters[side.other() as usize].clone());
            let twin = Rc::new(Twin::new(room, side, post).unwrap());
            let own = letters[side as usize].clone();
            mail.ways.push((own, twin.clone()));
            Self::Twin(twin)
        });
        (ends, mail)
    }
}

impl Line for FakeLine {
    fn change<R>(&self, change: impl FnOnce(&mut Pipe, Side) -> (R, bool)) -> R {
        let memory = || (Counting::attempts(), Counting::live());
        let watched = |pipe: &mut Pipe, side| {
            let before = memory();
            let result = change(pipe, side);
            assert_eq!(memory(), before, "memory moved with the lock held");
            result
        };
        match self {
            Self::Twin(twin) => twin.change(watched),
            Self::Shared { pipe, news, side } => {
                let mut pipe = pipe.try_borrow_mut().expect("a change in a change");
                let (result, for_other) = watched(&mut pipe, *side);
                if for_other {
                    news[side.other() as usize].set(true);
                }
                result
            }
        }
    }
}
