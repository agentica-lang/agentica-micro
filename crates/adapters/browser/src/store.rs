//! The calls of `Store` that wait for the page, which keeps what they write.

use std::cell::RefCell;

use micro_hosted::heap;
use micro_hosted::store::{Calls, Want};
use micro_ports::{HostCall, HostValue};

/// `Canvas` counts its tickets from 0 and `Link` from 1 << 63.
const FIRST_TICKET: u64 = 1 << 62;
const NO_MEMORY: &str = "no memory for what is kept";
/// The most bytes that the page holds for the calls it was asked, as they are
/// not in the heap of the program. A call past it waits for its turn.
const MAX_HELD: usize = 4 * 1024 * 1024;

/// Asks the page for what a call wants, under the number of the call.
type Ask<'a> = &'a dyn Fn(u32, Want, &str, &[u8]);

pub struct Store<'a> {
    ask: Ask<'a>,
    state: RefCell<State>,
}

#[derive(Default)]
struct State {
    calls: u32,
    /// In the order of the calls.
    parked: Vec<Parked>,
}

struct Parked {
    number: u32,
    want: Want,
    /// The bytes of the call and of its answer, at most.
    size: usize,
    /// Its name and its bytes, in the heap of the program, until it is asked.
    later: Option<(String, Vec<u8>)>,
    answer: Option<(i32, Vec<u8>)>,
    cancelled: bool,
}

impl State {
    fn has_room(&self, size: usize) -> bool {
        let asked = self.parked.iter().filter(|call| call.later.is_none());
        let held: usize = asked.map(|call| call.size).sum();
        held + size <= MAX_HELD
    }
}

fn ticket(number: u32) -> u64 {
    FIRST_TICKET + u64::from(number)
}

fn copy(bytes: &[u8]) -> Result<Vec<u8>, &'static str> {
    let mut copy = Vec::new();
    copy.try_reserve_exact(bytes.len()).map_err(|_| NO_MEMORY)?;
    copy.extend_from_slice(bytes);
    Ok(copy)
}

impl<'a> Store<'a> {
    pub fn new(ask: Ask<'a>) -> Self {
        let state = RefCell::default();
        Self { ask, state }
    }

    pub fn calls(&self) -> Calls<'_> {
        Calls::new(|want, name, value| {
            let state = &mut *self.state.borrow_mut();
            let size = value.len() + want.most();
            let waits = state.parked.iter().any(|call| call.later.is_some());
            let later = if waits || !state.has_room(size) {
                Some((name.to_string(), copy(value)?))
            } else {
                None
            };
            let number = state.calls;
            state.calls += 1;
            heap::host_io(|| {
                if later.is_none() {
                    (self.ask)(number, want, name, value);
                }
                state.parked.push(Parked {
                    number,
                    want,
                    size,
                    later,
                    answer: None,
                    cancelled: false,
                });
            });
            Ok(HostCall::Pending(ticket(number)))
        })
    }

    /// The answer of the page, as that of `Ops::call`.
    pub fn answered(&self, number: u32, found: i32, bytes: Vec<u8>) {
        let parked = &mut self.state.borrow_mut().parked;
        if let Some(call) = parked.iter_mut().find(|call| call.number == number) {
            call.answer = Some((found, bytes));
        }
    }

    /// A call that has its answer: its ticket, and what it returns, which the
    /// heap of the program pays for. Those that wait get its room.
    pub fn over(&self) -> Option<(u64, Result<HostValue, &'static str>)> {
        let state = &mut *self.state.borrow_mut();
        loop {
            let at = state.parked.iter().position(|call| call.answer.is_some())?;
            let call = state.parked.remove(at);
            self.ask_later(state);
            let (found, bytes) = call.answer?;
            let outcome = (!call.cancelled)
                .then(|| copy(&bytes).and_then(|bytes| call.want.answer(found, bytes)));
            heap::host_io(|| drop(bytes));
            if let Some(outcome) = outcome {
                return Some((ticket(call.number), outcome));
            }
        }
    }

    fn ask_later(&self, state: &mut State) {
        while let Some(at) = state.parked.iter().position(|call| call.later.is_some())
            && state.has_room(state.parked[at].size)
        {
            let call = &mut state.parked[at];
            if let Some((name, value)) = call.later.take() {
                heap::host_io(|| (self.ask)(call.number, call.want, &name, &value));
            }
        }
    }

    /// The task of this call is gone. What the page was asked to write stays, and
    /// the page holds it until it answers.
    pub fn cancel(&self, gone: u64) {
        let parked = &mut self.state.borrow_mut().parked;
        let Some(at) = parked.iter().position(|call| ticket(call.number) == gone) else {
            return;
        };
        if parked[at].later.is_some() {
            parked.remove(at);
        } else {
            parked[at].cancelled = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use micro_hosted::store::{MAX_FILE, NOT_THERE, Op};

    use super::*;

    #[test]
    fn a_call_waits_for_its_own_answer_and_a_cancelled_one_for_none() {
        let asked = RefCell::new(Vec::new());
        let ask = |number, want: Want, name: &str, value: &[u8]| {
            let (name, value) = (name.to_string(), value.to_vec());
            asked.borrow_mut().push((number, want.op, name, value));
        };
        let store = Store::new(&ask);
        let calls = store.calls();
        let [_, set, _, _, _, read, _, asset] = calls.functions();
        let text = |text: &str| HostValue::String(text.into());
        let parked = |call| match call {
            Ok(HostCall::Pending(ticket)) => ticket,
            other => panic!("{other:?}"),
        };
        let first = parked((set.call)(vec![text("k"), text("v")]));
        let gone = parked((read.call)(vec![text("a")]));
        let read = parked((read.call)(vec![text("b")]));
        let asset = parked((asset.call)(vec![text("c")]));
        assert_eq!(
            asked.take(),
            [
                (0, Op::KvSet, "k".into(), b"v".to_vec()),
                (1, Op::ReadFile, "a".into(), vec![]),
                (2, Op::ReadFile, "b".into(), vec![]),
                (3, Op::ReadAsset, "c".into(), vec![]),
            ]
        );
        assert_eq!(store.over(), None);

        // Its answer is there when it is cancelled, or comes after.
        store.answered(1, 1, vec![1]);
        store.cancel(gone);
        store.answered(1, 1, vec![1]);
        store.answered(3, -1, vec![]);
        store.answered(2, 2, vec![0, 255]);
        let bytes = HostValue::Bytes(vec![0, 255]);
        assert_eq!(store.over(), Some((read, Ok(bytes))));
        assert_eq!(store.over(), Some((asset, Err(NOT_THERE))));
        assert_eq!(store.over(), None);
        store.answered(0, 0, vec![]);
        assert_eq!(store.over(), Some((first, Ok(HostValue::Void))));
        assert!(store.state.borrow().parked.is_empty());
    }

    #[test]
    fn what_is_past_the_bound_waits_for_its_turn() {
        let asked = RefCell::new(Vec::new());
        let ask = |number, _: Want, _: &str, _: &[u8]| asked.borrow_mut().push(number);
        let store = Store::new(&ask);
        let calls = store.calls();
        let [get, _, _, _, _, _, write, _] = calls.functions();
        let text = |text: &str| HostValue::String(text.into());
        let file = || vec![text("f"), HostValue::Bytes(vec![7; MAX_FILE])];
        let tickets: Vec<_> = (0..7).map(|_| (write.call)(file())).collect();
        assert_eq!(tickets[6], Ok(HostCall::Pending(ticket(6))));
        // A read comes after the writes that were before it.
        (get.call)(vec![text("k")]).unwrap();
        assert_eq!(asked.take(), [0, 1, 2, 3]);

        // The page still has the bytes of a call that is cancelled.
        store.cancel(ticket(0));
        store.cancel(ticket(5));
        assert_eq!((store.over(), asked.take()), (None, vec![]));
        store.answered(0, 0, vec![]);
        assert_eq!((store.over(), asked.take()), (None, vec![4]));
        for number in [1, 2] {
            store.answered(number, 0, vec![]);
            let done = Some((ticket(number), Ok(HostValue::Void)));
            assert_eq!(store.over(), done);
        }
        assert_eq!(asked.take(), [6, 7]);
    }
}
