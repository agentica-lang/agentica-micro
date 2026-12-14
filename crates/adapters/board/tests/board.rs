#![allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use micro_board::{Board, Wiring, drive};
use micro_ports::Clock;
use micro_testkit::FakeHost;
use micro_vm::{Code, Exit, Vm};

macro_rules! program {
    ($name:literal) => {
        include_bytes!(concat!("../../../../fixtures/board/", $name, ".agcb"))
    };
}

const MS: u64 = 1_000_000;

/// UART 0 and 1. Input bytes arrive at a time; `now_ns` follows the fake
/// clock.
#[derive(Default)]
struct Wires {
    now_ns: u64,
    input: VecDeque<(u64, u8)>,
    sent: Vec<u8>,
    open: Vec<u32>,
}

struct Fake(Rc<RefCell<Wires>>);

impl Wiring for Fake {
    fn open_uart(&mut self, number: u32, _baud: u32) -> Result<(), &'static str> {
        if number > 1 {
            return Err("no such port");
        }
        self.0.borrow_mut().open.push(number);
        Ok(())
    }

    fn close_uart(&mut self, number: u32) {
        let mut wires = self.0.borrow_mut();
        let index = wires.open.iter().position(|n| *n == number);
        wires.open.remove(index.expect("closing an open uart"));
    }

    fn send(&mut self, number: u32, byte: u8) -> bool {
        assert_eq!(number, 0);
        self.0.borrow_mut().sent.push(byte);
        true
    }

    fn receive(&mut self, number: u32) -> Option<u8> {
        let mut wires = self.0.borrow_mut();
        let now = wires.now_ns;
        match wires.input.front() {
            Some((at, _)) if number == 0 && *at <= now => wires.input.pop_front().map(|(_, b)| b),
            _ => None,
        }
    }
}

struct Run {
    exit: Exit,
    stdout: String,
    wires: Wires,
    /// Ports the VM never released.
    left: usize,
    now_ns: u64,
}

fn run(bytes: &[u8], input: &[(u64, &[u8])]) -> Run {
    let wires = Rc::new(RefCell::new(Wires::default()));
    for (at, bytes) in input {
        let at = at * MS;
        wires
            .borrow_mut()
            .input
            .extend(bytes.iter().map(|b| (at, *b)));
    }
    let board = Board::new(Fake(wires.clone()));
    let mut host = FakeHost::new();
    let exit = board.with_functions(|registry| {
        let mut vm = Vm::load_with_registry(bytes, registry).expect("load");
        drive(&board, &mut vm, &mut host, |host, until, _| {
            let arrival = wires.borrow().input.front().map(|(at, _)| *at);
            let next = match (until, arrival) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            };
            host.wait_for(next);
            wires.borrow_mut().now_ns = host.now_ns();
        })
        .expect("not stuck")
    });
    let left = board.close_all();
    drop(board);
    Run {
        exit,
        stdout: String::from_utf8(host.stdout().to_vec()).expect("utf-8"),
        wires: Rc::try_unwrap(wires).ok().expect("one owner").into_inner(),
        left,
        now_ns: host.now_ns(),
    }
}

#[test]
fn echo_reads_until_the_line_goes_quiet() {
    let run = run(program!("echo"), &[(0, b"pi"), (5, b"ng\n")]);
    assert_eq!(run.exit, Exit::Code(0));
    assert_eq!(run.wires.sent, b"ping\n");
    assert!(run.wires.open.is_empty(), "the port closed at exit");
    assert_eq!(run.left, 0);
    assert!(run.now_ns >= 205 * MS, "the last read waited 200 ms");
}

#[test]
fn reads_with_nothing_pending_time_out_and_bad_arguments_are_errors() {
    let run = run(program!("timeout"), &[]);
    assert_eq!(run.exit, Exit::Code(0));
    assert_eq!(
        run.stdout,
        "false\nfalse\nfalse\nfalse\nfalse\nfalse\nfalse\n"
    );
    assert_eq!(run.now_ns, 50 * MS);
    assert!(run.wires.open.is_empty());
    assert_eq!(run.left, 0);
}

#[test]
fn a_cancelled_read_frees_the_port_for_the_next_one() {
    let run = run(program!("cancel"), &[(20, b"xy")]);
    assert_eq!(run.exit, Exit::Code(0));
    assert_eq!(run.stdout, "2\n");
    assert_eq!(run.wires.sent, b"xy");
    assert_eq!(run.left, 0);
}

#[test]
fn reads_waiting_on_one_port_get_the_bytes_in_order() {
    let run = run(program!("queue"), &[(5, b"a"), (10, b"b")]);
    assert_eq!(run.exit, Exit::Code(0));
    assert_eq!(run.stdout, "2\n1\nfalse\n");
    assert_eq!(run.wires.sent, b"ab");
    assert_eq!(run.left, 0);
}

#[test]
fn close_ends_a_waiting_read_and_a_dropped_port_is_released() {
    let run = run(program!("close"), &[]);
    assert_eq!(run.exit, Exit::Code(0));
    assert_eq!(run.stdout, "false\nfalse\ntrue\ntrue\nfalse\ntrue\n");
    assert!(run.wires.open.is_empty());
    assert_eq!(run.left, 0);
}

#[test]
fn exit_releases_ports_and_waiting_reads() {
    let run = run(program!("exit"), &[]);
    assert_eq!(run.exit, Exit::Code(3));
    assert!(run.wires.open.is_empty());
    assert_eq!(run.left, 0);
}

#[test]
fn a_module_the_board_lacks_is_refused_at_load() {
    let board = Board::new(Fake(Rc::default()));
    let code = board.with_functions(|registry| {
        Vm::load_with_registry(program!("radio"), registry)
            .err()
            .map(|error| error.code())
    });
    assert_eq!(code, Some(Code::LoadUnknownBuiltin));
}
