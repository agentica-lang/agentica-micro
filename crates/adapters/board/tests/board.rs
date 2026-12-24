#![allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
#![allow(clippy::arithmetic_side_effects)]

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use micro_board::{Board, Wiring, drive};
use micro_ports::Clock;
use micro_testkit::{Counting, FakeHost};
use micro_vm::{Code, Exit, Run, Status, Stuck, TURN_STEPS, Vm};

#[global_allocator]
static COUNTING: Counting = Counting;

macro_rules! program {
    ($name:literal) => {
        (
            $name,
            include_bytes!(concat!("../../../../fixtures/board/", $name, ".agcb")).as_slice(),
        )
    };
}

const MS: u64 = 1_000_000;

/// UART 0 and 1. Input bytes arrive at a time, or, for `late`, once the
/// UART has been asked for a byte `n` times (in the middle of a turn).
/// For `starve`, the first allocation after the n-th ask for a byte fails.
/// `now_ns` follows the fake clock.
#[derive(Default)]
struct Wires {
    now_ns: u64,
    input: VecDeque<(u64, u8)>,
    late: Option<(usize, &'static [u8])>,
    starve: Option<usize>,
    /// The first allocation after the first ask for the pin count fails.
    starve_pin: bool,
    receives: usize,
    sent: Vec<u8>,
    open: Vec<u32>,
    /// The two output pins, one bit each, as QEMU's FPGA LEDs.
    leds: u32,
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
        wires.receives += 1;
        if wires.starve == Some(wires.receives) {
            Counting::fail_next();
        }
        if let Some((n, bytes)) = wires.late
            && wires.receives >= n
        {
            wires.late = None;
            wires.input.extend(bytes.iter().map(|b| (0, *b)));
        }
        let now = wires.now_ns;
        match wires.input.front() {
            Some((at, _)) if number == 0 && *at <= now => wires.input.pop_front().map(|(_, b)| b),
            _ => None,
        }
    }

    fn pin_count(&self) -> u32 {
        if std::mem::take(&mut self.0.borrow_mut().starve_pin) {
            Counting::fail_next();
        }
        2
    }

    fn direct(&mut self, _pin: u32, output: bool) -> Result<(), &'static str> {
        if output {
            Ok(())
        } else {
            Err("the pin is output only")
        }
    }

    fn set_level(&mut self, pin: u32, high: bool) {
        let mut wires = self.0.borrow_mut();
        wires.leds = if high {
            wires.leds | 1 << pin
        } else {
            wires.leds & !(1 << pin)
        };
    }

    fn level(&self, pin: u32) -> bool {
        self.0.borrow().leds & 1 << pin != 0
    }

    fn reset_pin(&mut self, pin: u32) {
        self.set_level(pin, false);
    }
}

struct Row {
    program: (&'static str, &'static [u8]),
    /// Bytes for UART 0 and the millisecond they arrive.
    input: &'static [(u64, &'static [u8])],
    late: Option<(usize, &'static [u8])>,
    /// This many bytes of `x`, one each millisecond from 1 ms.
    drip: u64,
    exit: i64,
    stdout: &'static str,
    sent: &'static [u8],
    /// The fake clock at the end, in milliseconds, when it matters.
    end_ms: Option<u64>,
    /// The first allocation after the n-th ask for a byte fails.
    starve: Option<usize>,
    /// The first allocation after the first ask for the pin count fails.
    starve_pin: bool,
}

const fn row(program: (&'static str, &'static [u8]), stdout: &'static str) -> Row {
    Row {
        program,
        input: &[],
        late: None,
        drip: 0,
        exit: 0,
        stdout,
        sent: b"",
        end_ms: None,
        starve: None,
        starve_pin: false,
    }
}

/// What a run gives: exit, stdout, the bytes sent, the clock in ms, the
/// UARTs and resources left open, the most completed reads the board
/// remembered at once, and the LEDs left on.
fn run(row: &Row) -> (Exit, String, Vec<u8>, u64, Vec<u32>, usize, usize, u32) {
    let wires = Rc::new(RefCell::new(Wires {
        late: row.late,
        starve: row.starve,
        starve_pin: row.starve_pin,
        ..Wires::default()
    }));
    for (at, bytes) in row.input {
        let at = at * MS;
        wires
            .borrow_mut()
            .input
            .extend(bytes.iter().map(|b| (at, *b)));
    }
    for at in 1..=row.drip {
        wires.borrow_mut().input.push_back((at * MS, b'x'));
    }
    let board = Board::new(Fake(wires.clone()));
    let mut host = FakeHost::new();
    let mut held = 0;
    let exit = board.with_functions(|registry| {
        let mut vm = Vm::load_with_registry(row.program.1, registry).expect("load");
        drive(&board, &mut vm, &mut host, |host, until, _| {
            let arrival = wires.borrow().input.front().map(|(at, _)| *at);
            let next = match (until, arrival) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            };
            held = held.max(board.held());
            host.wait_for(next);
            wires.borrow_mut().now_ns = host.now_ns();
        })
        .expect("not stuck")
    });
    let left = board.close_all();
    drop(board);
    let wires = Rc::try_unwrap(wires).ok().expect("one owner").into_inner();
    let stdout = String::from_utf8(host.stdout().to_vec()).expect("utf-8");
    (
        exit,
        stdout,
        wires.sent,
        host.now_ns() / MS,
        wires.open,
        left,
        held,
        wires.leds,
    )
}

#[test]
fn serial_programs() {
    let rows = [
        // A line in two pieces, echoed until the line is quiet for 200 ms.
        Row {
            input: &[(0, b"pi"), (5, b"ng\n")],
            sent: b"ping\n",
            end_ms: Some(205),
            ..row(program!("echo"), "")
        },
        // An echo of 300 bytes that come one per millisecond: the board
        // forgets each read once its task has the bytes.
        Row {
            drip: 300,
            sent: &[b'x'; 300],
            end_ms: Some(500),
            ..row(program!("echo"), "")
        },
        // Nothing pending: a timeout of 0 answers at once, 50 waits 50 ms;
        // bad arguments and a second open are errors.
        Row {
            end_ms: Some(50),
            ..row(
                program!("timeout"),
                "false\nfalse\nfalse\nfalse\nfalse\nfalse\nfalse\n",
            )
        },
        // A program builds the bytes it sends.
        Row {
            sent: b"hi 2\nok\n",
            ..row(program!("hello"), "8\n")
        },
        // A timeout of 0 answers without parking: main goes on first.
        row(program!("order"), "false\nmain\nother\n"),
        // A reader cancelled while waiting frees the port for the next read.
        Row {
            input: &[(20, b"xy")],
            sent: b"xy",
            ..row(program!("cancel"), "2\n")
        },
        // Bytes completed to a reader that is cancelled before it runs go
        // to the next read.
        Row {
            late: Some((2, b"xy")),
            sent: b"xy",
            ..row(program!("race"), "2\n")
        },
        // The same when another task's turn comes between the completion
        // and the cancel: the board keeps the read's place while its task
        // has not taken the bytes.
        Row {
            late: Some((2, b"xy")),
            sent: b"xy",
            ..row(program!("longrace"), "2\n")
        },
        // Two such readers: their bytes come back in the order they came.
        Row {
            late: Some((5, b"ab")),
            sent: b"ab",
            ..row(program!("giveback"), "2\n")
        },
        // A read that took given-back bytes and is cancelled puts them
        // back before the rest.
        Row {
            late: Some((5, b"ab")),
            sent: b"ab",
            ..row(program!("restash"), "2\n")
        },
        // A cancelled read's bytes come before newer bytes even when the
        // next read is made in the turn of the cancel.
        Row {
            late: Some((2, b"xy")),
            sent: b"xy",
            ..row(program!("sameturn"), "1\n1\n")
        },
        // Given-back bytes split by a byte another task took are read in
        // two pieces, never across the gap.
        Row {
            late: Some((6, b"abc")),
            sent: b"ac",
            ..row(program!("gap"), "true\n1\n1\n")
        },
        // Reads waiting on one port get the bytes in order.
        Row {
            input: &[(5, b"a"), (10, b"b")],
            sent: b"ab",
            ..row(program!("queue"), "2\n1\nfalse\n")
        },
        // A byte that comes in the middle of a turn goes to the read that
        // was waiting, not to a new read made in that turn.
        Row {
            late: Some((4, b"x")),
            sent: b"x",
            ..row(program!("midturn"), "false\n1\n")
        },
        // A read behind one that times out gets the next bytes.
        Row {
            input: &[(10, b"z")],
            ..row(program!("between"), "false\ntrue\n")
        },
        // close ends a waiting read; a dropped port is released at the end
        // of the turn, so it can be opened again after a sleep.
        row(program!("close"), "false\nfalse\ntrue\ntrue\nfalse\ntrue\n"),
        // A port closed with a read waiting can be opened again at once.
        Row {
            input: &[(20, b"ok")],
            sent: b"ok",
            ..row(program!("reopen"), "false\n2\n")
        },
        // A port held only by its read stays open until the read ends; once
        // dropped it closes at the end of the turn, so opening it again in
        // the same turn fails.
        Row {
            input: &[(10, b"q")],
            ..row(program!("temp"), "true\nfalse\n")
        },
        // A read the board has no room to remember fails at once, not at
        // its deadline.
        Row {
            starve: Some(5),
            end_ms: Some(2),
            ..row(program!("starve"), "false\n")
        },
        // Gpio: numbers outside 0..=1 fail, also past u32; a pin writes
        // only once it is an output, reads back its level, and cannot go
        // back to an input; a pin is opened once.
        row(
            program!("gpio"),
            "false\nfalse\nfalse\ntrue\ntrue\nfalse\ntrue\nfalse\nfalse\nfalse\n",
        ),
        // A pin dropped when its task ends is released, which turns it
        // off, and can be opened again.
        row(program!("pins"), "true\nfalse\n"),
        // A pin opened after another was released gets a new id, not the
        // id of a pin still open.
        row(program!("pinids"), "false\ntrue\n"),
        // A pin opened in a function is free again once the function
        // returns: by a return, a tail call, or into `map`.
        row(
            program!("release"),
            "true\ntrue\ntrue\ntrue\ntrue\n[true]\ntrue\n[true]\ntrue\n12\n",
        ),
        // The edges of the clear: a register that caller and callee share, the
        // last register of a frame replaced by a tail call, and a turn that
        // ends before the tail callee writes over the replaced frame.
        row(program!("releasecap"), "3\ntrue\ntrue\ntrue\ntrue\n"),
        row(program!("releasetop"), "true\ntrue\n8\n"),
        row(program!("releasetail"), "4\n12\n"),
        // An open the board has no room to record fails and keeps nothing.
        Row {
            starve_pin: true,
            ..row(program!("pinstarve"), "false\ntrue\n")
        },
        // System.exit with a parked read and an open port.
        Row {
            exit: 3,
            ..row(program!("exit"), "")
        },
    ];
    let only = std::env::var("MICRO_CASE").ok();
    let mut failures = Vec::new();
    let mut ran = 0;
    for row in rows
        .iter()
        .filter(|row| only.as_deref().is_none_or(|name| name == row.program.0))
    {
        ran += 1;
        let (exit, stdout, sent, end_ms, open, left, held, leds) = run(row);
        let want_end = row.end_ms.unwrap_or(end_ms);
        let got = (
            exit,
            stdout.as_str(),
            sent.as_slice(),
            end_ms,
            open.len(),
            left,
            held <= 2,
            leds,
        );
        let want = (
            Exit::Code(row.exit),
            row.stdout,
            row.sent,
            want_end,
            0,
            0,
            true,
            0,
        );
        if got != want {
            failures.push(format!("  {}: got {got:?}, want {want:?}", row.program.0));
        }
    }
    assert!(ran > 0, "no row named {only:?}");
    assert!(
        failures.is_empty(),
        "{} rows failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn a_module_the_board_lacks_is_refused_at_load() {
    let board = Board::new(Fake(Rc::default()));
    let code = board.with_functions(|registry| {
        Vm::load_with_registry(program!("radio").1, registry)
            .err()
            .map(|error| error.code())
    });
    assert_eq!(code, Some(Code::LoadUnknownBuiltin));
}

#[test]
fn a_stuck_run_closes_its_ports_and_resets_its_pins() {
    let wires = Rc::new(RefCell::new(Wires::default()));
    let board = Board::new(Fake(wires.clone()));
    let mut host = FakeHost::new();
    let result = board.with_functions(|registry| {
        let mut vm = Vm::load_with_registry(program!("stuck").1, registry).expect("load");
        drive(&board, &mut vm, &mut host, |_, _, _| {})
    });
    assert_eq!(result, Err(Stuck));
    assert_eq!(wires.borrow().open, Vec::<u32>::new());
    assert_eq!(wires.borrow().leds, 0);
    assert_eq!(board.close_all(), 0);
}

#[test]
fn close_all_counts_what_a_dropped_vm_kept() {
    let wires = Rc::new(RefCell::new(Wires::default()));
    let board = Board::new(Fake(wires.clone()));
    let mut host = FakeHost::new();
    let status = board.with_functions(|registry| {
        let mut vm = Vm::load_with_registry(program!("stuck").1, registry).expect("load");
        vm.run(&mut host, TURN_STEPS)
    });
    assert!(matches!(status, Status::Waiting(_)), "{status:?}");
    assert_eq!((wires.borrow().open.len(), wires.borrow().leds), (1, 1));
    assert_eq!(board.close_all(), 2);
    assert_eq!((wires.borrow().open.len(), wires.borrow().leds), (0, 0));
}
