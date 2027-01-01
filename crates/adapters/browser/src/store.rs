//! The calls of `Store` that wait for the page, which keeps what they write.

use std::cell::RefCell;

use micro_hosted::heap;
use micro_hosted::store::{Calls, Want};
use micro_ports::{HostCall, HostValue};

/// `Canvas` counts its tickets from 0 and `Link` from 1 << 63.
const FIRST_TICKET: u64 = 1 << 62;
const NO_MEMORY: &str = "no memory for what is kept";

/// Asks the page for what a call wants, under the number of the call.
type Ask<'a> = &'a dyn Fn(u32, Want, &str, &[u8]);

pub struct Store<'a> {
    ask: Ask<'a>,
    state: RefCell<State>,
}

#[derive(Default)]
struct State {
    asked: u32,
    parked: Vec<Parked>,
}

struct Parked {
    number: u32,
    want: Want,
    answer: Option<(i32, Vec<u8>)>,
}

fn ticket(number: u32) -> u64 {
    FIRST_TICKET + u64::from(number)
}

impl<'a> Store<'a> {
    pub fn new(ask: Ask<'a>) -> Self {
        let state = RefCell::default();
        Self { ask, state }
    }

    pub fn calls(&self) -> Calls<'_> {
        Calls::new(|want, name, value| {
            heap::host_io(|| {
                let state = &mut *self.state.borrow_mut();
                let (number, answer) = (state.asked, None);
                state.asked += 1;
                state.parked.push(Parked {
                    number,
                    want,
                    answer,
                });
                (self.ask)(number, want, name, value);
                Ok(HostCall::Pending(ticket(number)))
            })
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
    /// heap of the program pays for.
    pub fn over(&self) -> Option<(u64, Result<HostValue, &'static str>)> {
        let parked = &mut self.state.borrow_mut().parked;
        let at = parked.iter().position(|call| call.answer.is_some())?;
        let call = parked.remove(at);
        let (found, bytes) = call.answer?;
        let mut own = Vec::new();
        let outcome = match own.try_reserve_exact(bytes.len()) {
            Ok(()) => {
                own.extend_from_slice(&bytes);
                call.want.answer(found, own)
            }
            Err(_) => Err(NO_MEMORY),
        };
        heap::host_io(|| drop(bytes));
        Some((ticket(call.number), outcome))
    }

    /// The task of this call is gone. What it wrote stays.
    pub fn cancel(&self, gone: u64) {
        let cancel = |state: &mut State| state.parked.retain(|call| ticket(call.number) != gone);
        heap::host_io(|| cancel(&mut self.state.borrow_mut()));
    }
}

#[cfg(test)]
mod tests {
    use micro_hosted::store::{NOT_THERE, Op};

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
}
