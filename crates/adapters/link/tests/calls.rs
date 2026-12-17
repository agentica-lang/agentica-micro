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

/// Two VMs that look at their calls only when the contract tells them to. In
/// each step a side without news must have nothing to do, or a wake was lost.
#[test]
fn no_wake_is_lost_and_what_is_sent_comes_once_in_order() {
    let mut pair = pair(40);
    let mut seed = 1u64;
    let mut random = |below: u64| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 33) % below
    };
    let mut waiting: [Vec<u64>; 2] = Default::default();
    // What each side sent for sure, and what came out at the other.
    let mut sent: [Vec<u64>; 2] = Default::default();
    let mut came: [Vec<u64>; 2] = Default::default();
    let (mut now, mut waited) = (0, 0);
    for ticket in 1..40_000u64 {
        let me = random(2) as usize;
        let until = now + random(30);
        let calls = &mut pair.ends[me];
        let mut answers = Vec::new();
        let mut waits = false;
        match random(9) {
            0..=3 => {
                let mut bytes = ticket.to_le_bytes().to_vec();
                bytes.resize(8 + random(33) as usize, 0);
                let done = calls.send(ticket, bytes, now, until).unwrap();
                waits = done.is_none();
                answers.extend(done.map(|sent| (ticket, Answer::Sent(sent))));
            }
            4..=6 => {
                let done = calls.receive(ticket, now, until).unwrap();
                waits = done.is_none();
                answers.extend(done.map(|got| (ticket, Answer::Received(got))));
            }
            7 if !waiting[me].is_empty() => {
                let index = random(waiting[me].len() as u64) as usize;
                calls.cancel(waiting[me].swap_remove(index), None);
                pair.news[me].set(true);
            }
            _ => now += random(8),
        }
        if waits {
            waiting[me].push(ticket);
            waited += 1;
        }
        let mut mine = me;
        loop {
            for (ticket, answer) in answers.drain(..) {
                waiting[mine].retain(|other| *other != ticket);
                match answer {
                    Answer::Sent(Sent::Done) => sent[mine].push(ticket),
                    Answer::Received(Received::Message(bytes)) => {
                        let ticket = u64::from_le_bytes(bytes[..8].try_into().unwrap());
                        came[1 - mine].push(ticket);
                    }
                    Answer::Sent(Sent::TimedOut) | Answer::Received(Received::TimedOut) => {}
                    other => panic!("{other:?}"),
                }
            }
            let due = |side: &usize| {
                let deadline = pair.ends[*side].next_deadline();
                pair.news[*side].take() || deadline.is_some_and(|due| due <= now)
            };
            let Some(side) = (0..2).find(due) else {
                break;
            };
            mine = side;
            answers = all_done(&mut pair.ends[side], now);
            let deadline = pair.ends[side].next_deadline();
            assert!(deadline.is_none_or(|due| due > now), "a call past its time");
        }
        if random(4) == 0 {
            for calls in &mut pair.ends {
                assert_eq!(calls.next_done(now), None, "a lost wake");
            }
        }
    }
    for (side, calls) in pair.ends.iter_mut().enumerate().rev() {
        for ticket in waiting[side].drain(..) {
            calls.cancel(ticket, None);
        }
        while let Ok(Some(Received::Message(bytes))) = calls.receive(0, now, now) {
            came[1 - side].push(u64::from_le_bytes(bytes[..8].try_into().unwrap()));
        }
    }
    assert!(
        waited > 5_000 && sent[0].len() > 2_000,
        "{waited} {}",
        sent[0].len()
    );
    assert_eq!(sent, came);
}
