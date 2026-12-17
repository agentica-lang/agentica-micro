#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation
)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use micro_link::{Answer, Calls, End, Line, Pipe, Received, Sent, Side};
use micro_testkit::Counting;

#[global_allocator]
static COUNTING: Counting = Counting;

/// Both ends of a pipe on one thread. It holds its user to the contract of
/// `Line`: no `change` inside another, and no memory asked for or freed there.
struct FakeLine {
    pipe: Rc<RefCell<Pipe>>,
    news: Rc<[Cell<bool>; 2]>,
    side: Side,
}

impl Line for FakeLine {
    fn change<R>(&self, change: impl FnOnce(&mut Pipe, Side) -> (R, bool)) -> R {
        let mut pipe = self.pipe.try_borrow_mut().expect("a change in a change");
        let memory = || (Counting::attempts(), Counting::live());
        let before = memory();
        let (result, news) = change(&mut pipe, self.side);
        assert_eq!(memory(), before, "memory moved with the lock held");
        drop(pipe);
        if news {
            self.news[self.side.other() as usize].set(true);
        }
        result
    }
}

struct Pair {
    ends: [Calls<FakeLine>; 2],
    news: Rc<[Cell<bool>; 2]>,
}

fn pair(room: usize) -> Pair {
    let pipe = Rc::new(RefCell::new(Pipe::new(room).unwrap()));
    let news = Rc::new([Cell::new(false), Cell::new(false)]);
    let ends = [Side::Parent, Side::Child].map(|side| {
        Calls::new(FakeLine {
            pipe: pipe.clone(),
            news: news.clone(),
            side,
        })
    });
    Pair { ends, news }
}

fn message(bytes: &[u8]) -> Received {
    Received::Message(bytes.to_vec())
}

fn all_done(calls: &mut Calls<FakeLine>, now: u64) -> Vec<(u64, Answer)> {
    std::iter::from_fn(|| calls.next_done(now)).collect()
}

#[test]
fn waiting_senders_go_in_turn_and_a_big_message_does_not_wait() {
    let mut pair = pair(10);
    let [one, two] = &mut pair.ends;
    assert_eq!(one.send(0, vec![0; 5], 0, 9), Ok(Some(Sent::Done)));
    assert_eq!(one.send(1, vec![1; 10], 0, 9), Ok(None));
    // It fits now, but waits for its turn.
    assert_eq!(one.send(2, vec![2; 1], 0, 9), Ok(None));
    assert_eq!(one.send(3, vec![3; 1], 0, 0), Ok(Some(Sent::TimedOut)));
    assert_eq!(one.send(4, vec![4; 11], 0, 9), Ok(Some(Sent::TooBig)));
    assert_eq!(one.next_deadline(), Some(9));
    assert_eq!(one.next_done(0), None);
    for (taken, ticket) in [(vec![0; 5], 1), (vec![1; 10], 2)] {
        pair.news[0].set(false);
        assert_eq!(two.receive(0, 0, 0), Ok(Some(message(&taken))));
        assert!(pair.news[0].get());
        assert_eq!(all_done(one, 0), [(ticket, Answer::Sent(Sent::Done))]);
    }
    assert_eq!(two.receive(0, 0, 0), Ok(Some(message(&[2]))));
    assert_eq!(two.receive(0, 0, 0), Ok(Some(Received::TimedOut)));
}

#[test]
fn a_call_whose_time_ends_in_the_queue_does_nothing_when_its_turn_comes() {
    let mut pair = pair(1);
    let [one, two] = &mut pair.ends;
    assert_eq!(one.send(0, vec![0], 0, 0), Ok(Some(Sent::Done)));
    assert_eq!(one.send(1, vec![], 0, 5), Ok(None));
    assert_eq!(one.send(2, vec![], 0, 5), Ok(None));
    assert_eq!(one.send(3, vec![], 0, 50), Ok(None));
    assert_eq!(two.receive(0, 0, 0), Ok(Some(message(&[0]))));
    // Room and the time of both come in one pass: the first has its last try,
    // the second never had a turn.
    let done = [
        (2, Answer::Sent(Sent::TimedOut)),
        (1, Answer::Sent(Sent::Done)),
    ];
    assert_eq!(all_done(one, 5), done);
    assert_eq!(two.receive(0, 5, 0), Ok(Some(message(&[]))));
    assert_eq!(all_done(one, 5), [(3, Answer::Sent(Sent::Done))]);
    assert_eq!(two.receive(0, 5, 0), Ok(Some(message(&[]))));

    assert_eq!(two.receive(1, 5, 7), Ok(None));
    assert_eq!(two.receive(2, 5, 7), Ok(None));
    let sent = one.send(4, vec![4], 5, 5);
    assert_eq!(sent, Ok(Some(Sent::Done)));
    let done = [
        (2, Answer::Received(Received::TimedOut)),
        (1, Answer::Received(message(&[4]))),
    ];
    assert_eq!(all_done(two, 7), done);
    // A message that came for a call that waits is not for a later one.
    assert_eq!(two.receive(6, 7, 9), Ok(None));
    assert_eq!(one.send(7, vec![7], 7, 7), Ok(Some(Sent::Done)));
    assert_eq!(two.receive(8, 7, 7), Ok(Some(Received::TimedOut)));
    let done = [(6, Answer::Received(message(&[7])))];
    assert_eq!(all_done(two, 7), done);
    // None left the pipe broken, nor took what the next call gets.
    assert_eq!(one.send(5, vec![5], 7, 7), Ok(Some(Sent::Done)));
    assert_eq!(two.receive(3, 7, 7), Ok(Some(message(&[5]))));
}

#[test]
fn a_call_that_comes_first_after_its_time_had_no_turn() {
    let mut pair = pair(1);
    let [one, two] = &mut pair.ends;
    assert_eq!(one.send(0, vec![0], 0, 0), Ok(Some(Sent::Done)));
    assert_eq!(one.send(1, vec![1], 0, 100), Ok(None));
    assert_eq!(one.send(2, vec![2], 0, 5), Ok(None));
    assert_eq!(two.receive(0, 10, 0), Ok(Some(message(&[0]))));
    one.cancel(1, None);
    let late = Answer::Sent(Sent::TimedOut);
    assert_eq!(all_done(one, 10), [(2, late)]);

    assert_eq!(two.receive(1, 10, 100), Ok(None));
    assert_eq!(two.receive(2, 10, 15), Ok(None));
    assert_eq!(one.send(3, vec![3], 20, 0), Ok(Some(Sent::Done)));
    two.cancel(1, None);
    let late = Answer::Received(Received::TimedOut);
    assert_eq!(all_done(two, 20), [(2, late)]);
    assert_eq!(two.receive(3, 20, 0), Ok(Some(message(&[3]))));
}

#[test]
fn a_cancelled_call_sends_nothing_and_gives_its_message_back() {
    let mut pair = pair(20);
    let [one, two] = &mut pair.ends;
    for ticket in 1..=3 {
        assert_eq!(two.receive(ticket, 0, 9), Ok(None));
    }
    for n in 1..=4 {
        assert_eq!(one.send(0, vec![n], 0, 0), Ok(Some(Sent::Done)));
    }
    assert_eq!(all_done(two, 0).len(), 3);
    two.forget(|ticket| ticket != 1);
    // In any order, they go back to their places, with no memory asked for.
    let unread = [(3, vec![3]), (2, vec![2])];
    Counting::with_limit(0, || {
        for (ticket, message) in unread {
            two.cancel(ticket, Some(message));
        }
    });
    two.cancel(1, None);
    for n in 2..=4 {
        assert_eq!(two.receive(9, 0, 0), Ok(Some(message(&[n]))));
    }
    assert_eq!(one.send(5, vec![0; 20], 0, 0), Ok(Some(Sent::Done)));
    assert_eq!(one.send(6, vec![6], 0, 9), Ok(None));
    assert_eq!(one.send(7, vec![7], 0, 9), Ok(None));
    one.cancel(6, None);
    assert_eq!(two.receive(9, 0, 0), Ok(Some(message(&[0; 20]))));
    assert_eq!(all_done(one, 0), [(7, Answer::Sent(Sent::Done))]);
    assert_eq!(two.receive(9, 0, 0), Ok(Some(message(&[7]))));
}

#[test]
fn each_end_wakes_every_call_that_waits() {
    for end in [End::Closed, End::Ended, End::Crashed] {
        let mut pair = pair(1);
        let [one, two] = &mut pair.ends;
        assert_eq!(two.send(1, vec![1], 0, 9), Ok(Some(Sent::Done)));
        assert_eq!(one.receive(0, 0, 0), Ok(Some(message(&[1]))));
        assert_eq!(one.receive(1, 0, 9), Ok(None));
        assert_eq!(one.receive(2, 0, 9), Ok(None));
        assert_eq!(one.send(3, vec![3], 0, 9), Ok(Some(Sent::Done)));
        assert_eq!(one.send(4, vec![4], 0, 9), Ok(None));
        match end {
            End::Closed => two.close(),
            _ => two.leave(end, "why"),
        }
        assert!(pair.news[0].get());
        let over = |ticket| (ticket, Answer::Received(Received::Over(end)));
        let mut done = vec![over(1), over(2)];
        if end != End::Closed {
            done.insert(0, (4, Answer::Sent(Sent::Over(end))));
        }
        assert_eq!(all_done(one, 0), done);
        assert_eq!(
            one.reason().unwrap(),
            if end == End::Crashed { "why" } else { "" }
        );
    }
    let mut pair = pair(1);
    let [one, _] = &mut pair.ends;
    assert_eq!(one.send(0, vec![0], 0, 9), Ok(Some(Sent::Done)));
    assert_eq!(one.send(1, vec![1], 0, 9), Ok(None));
    one.close();
    let closed = Answer::Sent(Sent::Over(End::Closed));
    assert_eq!(all_done(one, 0), [(1, closed)]);
}

#[test]
fn a_message_that_the_heap_refuses_stays() {
    let mut pair = pair(1000);
    let [one, two] = &mut pair.ends;
    assert_eq!(one.send(0, vec![7; 1000], 0, 0), Ok(Some(Sent::Done)));
    let refused = Counting::with_limit(999, || two.receive(1, 0, 0));
    assert_eq!(refused, Ok(Some(Received::NoHeap)));
    assert!(Counting::with_limit(0, || one.send(2, Vec::new(), 0, 9)).is_err());
    assert_eq!(one.next_deadline(), None);
    assert_eq!(two.receive(3, 0, 0), Ok(Some(message(&[7; 1000]))));
}

/// Two VMs that look at their calls only when the contract tells them to.
struct Run {
    pair: Pair,
    now: u64,
    waiting: [Vec<u64>; 2],
    /// What each side sent for sure, and what came out at the other.
    sent: [Vec<u64>; 2],
    came: [Vec<u64>; 2],
    ended: bool,
}

impl Run {
    fn answer(&mut self, side: usize, ticket: u64, answer: Answer) {
        self.waiting[side].retain(|other| *other != ticket);
        match answer {
            Answer::Sent(Sent::Done) => self.sent[side].push(ticket),
            Answer::Received(Received::Message(bytes)) => {
                let ticket = u64::from_le_bytes(bytes[..8].try_into().unwrap());
                self.came[1 - side].push(ticket);
            }
            Answer::Sent(Sent::TimedOut) | Answer::Received(Received::TimedOut) => {}
            Answer::Sent(Sent::Over(_)) | Answer::Received(Received::Over(_)) if self.ended => {}
            other => panic!("{other:?}"),
        }
    }

    /// One send or receive; `true` when it waits.
    fn call(&mut self, side: usize, ticket: u64, message: Option<usize>, wait: u64) -> bool {
        let (calls, now) = (&mut self.pair.ends[side], self.now);
        let done = if let Some(more) = message {
            let mut bytes = ticket.to_le_bytes().to_vec();
            bytes.resize(8 + more, 0);
            let sent = calls.send(ticket, bytes, now, now + wait);
            sent.unwrap().map(Answer::Sent)
        } else {
            let received = calls.receive(ticket, now, now + wait);
            received.unwrap().map(Answer::Received)
        };
        let waits = done.is_none();
        self.waiting[side].push(ticket);
        if let Some(answer) = done {
            self.answer(side, ticket, answer);
        }
        waits
    }

    /// Serves the sides that have news or a call at its time, and no other.
    fn settle(&mut self) {
        let due = |run: &Self, side: usize| {
            let deadline = run.pair.ends[side].next_deadline();
            run.pair.news[side].take() || deadline.is_some_and(|due| due <= run.now)
        };
        while let Some(side) = (0..2).find(|side| due(self, *side)) {
            for (ticket, answer) in all_done(&mut self.pair.ends[side], self.now) {
                self.answer(side, ticket, answer);
            }
            let deadline = self.pair.ends[side].next_deadline();
            assert!(deadline.is_none_or(|due| due > self.now), "past its time");
        }
    }
}

/// In each step a side without news must have nothing to do, or a wake was
/// lost. Each run ends with calls that wait, when a side closes or leaves.
#[test]
fn no_wake_is_lost_and_what_is_sent_comes_once_in_order() {
    let mut seed = 1u64;
    let mut random = |below: u64| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 33) % below
    };
    let (mut waited, mut sent, mut cut) = (0, 0, 0);
    for round in 0..200 {
        let mut run = Run {
            pair: pair(40),
            now: 0,
            waiting: Default::default(),
            sent: Default::default(),
            came: Default::default(),
            ended: false,
        };
        for ticket in 1..200 {
            let side = random(2) as usize;
            match random(9) {
                0..=3 => {
                    let more = Some(random(33) as usize);
                    waited += usize::from(run.call(side, ticket, more, random(30)));
                }
                4..=6 => waited += usize::from(run.call(side, ticket, None, random(30))),
                7 if !run.waiting[side].is_empty() => {
                    let index = random(run.waiting[side].len() as u64) as usize;
                    let ticket = run.waiting[side].swap_remove(index);
                    run.pair.ends[side].cancel(ticket, None);
                    run.pair.news[side].set(true);
                }
                _ => run.now += random(8),
            }
            run.settle();
            if random(4) == 0 {
                for calls in &mut run.pair.ends {
                    assert_eq!(calls.next_done(run.now), None, "a lost wake");
                }
            }
        }
        // No call ends by its time now: only the end can wake them.
        let side = random(2) as usize;
        run.call(1 - side, 1000, None, 1 << 40);
        run.call(1 - side, 1001, Some(32), 1 << 40);
        run.call(1 - side, 1002, Some(32), 1 << 40);
        run.call(side, 1003, Some(32), 1 << 40);
        run.settle();
        cut += run.waiting[1 - side].len();
        run.ended = true;
        let leaves = round % 2 == 0;
        if leaves {
            // Its program is gone, and its calls with it.
            run.pair.ends[side].leave(End::Ended, "");
            for ticket in run.waiting[side].drain(..) {
                run.pair.ends[side].cancel(ticket, None);
            }
        } else {
            for calls in &run.pair.ends {
                calls.close();
            }
        }
        run.settle();
        for side in 0..2 {
            while run.came[1 - side].len() < run.sent[1 - side].len() && !leaves {
                assert!(!run.call(side, 1004, None, 0));
            }
        }
        while leaves && run.came[side].len() < run.sent[side].len() {
            assert!(!run.call(1 - side, 1004, None, 0));
        }
        assert_eq!(run.waiting, [vec![], vec![]], "a call outlived the pipe");
        assert_eq!(run.came[side], run.sent[side]);
        // What the side that left did not take is lost, and nothing else.
        assert!(run.sent[1 - side].starts_with(&run.came[1 - side]));
        sent += run.sent[side].len();
    }
    assert!(
        waited > 5_000 && sent > 2_000 && cut > 200,
        "{waited} {sent} {cut}"
    );
}
