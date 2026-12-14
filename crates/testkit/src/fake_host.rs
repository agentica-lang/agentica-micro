use std::cell::RefCell;
use std::collections::VecDeque;
use std::num::NonZeroUsize;
use std::rc::Rc;

use micro_ports::{
    Clock, CoarseClock, Console, HostCall, HostFunction, HostReturn, HostType, HostValue, Memory,
    StdinRead, WriteError,
};

use crate::counting::Counting;

/// What the next `read_stdin` finds. Once the script is used up, stdin is at EOF.
pub enum StdinEvent {
    Chunk(Vec<u8>),
    /// One read finds no data.
    Pending,
    Eof,
    EofOnce,
}

/// An in-memory host. Time moves only when a test moves it, so no test sleeps.
pub struct FakeHost {
    now_ns: u64,
    coarse: Option<CoarseClock>,
    wall_ms: Option<i64>,
    stdin: VecDeque<StdinEvent>,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    pub notices: Vec<Vec<u8>>,
    pub flushes: usize,
    waits: u32,
    max_waits: u32,
    stdout_fail: Option<(usize, WriteError)>,
    stderr_fail: Option<(usize, WriteError)>,
}

impl Default for FakeHost {
    fn default() -> Self {
        Self {
            now_ns: 0,
            coarse: None,
            wall_ms: Some(1_750_000_000_000),
            stdin: VecDeque::new(),
            stdout: Vec::new(),
            stderr: Vec::new(),
            notices: Vec::new(),
            flushes: 0,
            waits: 0,
            max_waits: 100_000,
            stdout_fail: None,
            stderr_fail: None,
        }
    }
}

impl FakeHost {
    pub fn echo(
        params: &[micro_ports::HostType],
        ty: micro_ports::HostType,
    ) -> micro_ports::HostFunction<'_> {
        micro_ports::HostFunction {
            key: "Board.echo",
            params,
            returns: micro_ports::HostReturn::Value(ty),
            call: &|mut args| args.pop().map(HostCall::Done).ok_or("missing argument"),
        }
    }

    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_coarse(mut self, sample: CoarseClock) -> Self {
        self.coarse = Some(sample);
        self
    }

    pub fn with_wall_ms(mut self, wall_ms: Option<i64>) -> Self {
        self.wall_ms = wall_ms;
        self
    }

    pub fn with_stdin_script(mut self, script: Vec<StdinEvent>) -> Self {
        self.stdin = script.into();
        self
    }

    /// The most `wait_for` calls before the test fails.
    pub fn with_max_waits(mut self, max: u32) -> Self {
        self.max_waits = max;
        self
    }

    /// A stdout whose writes fail with `error` from the `n`-th on (counting
    /// from 0): `n` writes go through first.
    pub fn with_stdout_fail_after(mut self, n: usize, error: WriteError) -> Self {
        self.stdout_fail = Some((n, error));
        self
    }

    /// The same for stderr.
    pub fn with_stderr_fail_after(mut self, n: usize, error: WriteError) -> Self {
        self.stderr_fail = Some((n, error));
        self
    }

    /// The `wait` of a test: move the clock to the deadline (a wait with none,
    /// for stdin, leaves it alone). Too many calls fail the test, so a VM that
    /// never progresses cannot hang it.
    pub fn wait_for(&mut self, until_ns: Option<u64>) {
        self.waits += 1;
        assert!(
            self.waits <= self.max_waits,
            "the VM waited {} times without finishing",
            self.max_waits
        );
        if let Some(ns) = until_ns {
            let previous_ms = self.now_ns / 1_000_000;
            self.now_ns = self.now_ns.max(ns);
            if let Some(sample) = &mut self.coarse {
                let elapsed_ms = self.now_ns / 1_000_000 - previous_ms;
                sample.now_ms = sample.now_ms.saturating_add(elapsed_ms);
            }
        }
    }

    pub fn stdout(&self) -> &[u8] {
        &self.stdout
    }

    pub fn stderr(&self) -> &[u8] {
        &self.stderr
    }
}

#[derive(Default)]
struct BoardState {
    counters: Vec<i64>,
    serial: VecDeque<u8>,
    next_ticket: u64,
    pending: Vec<u64>,
}

/// A test host module: a counter resource (`Board.create`, `Board.bump`,
/// `Board.current`) and a parking serial read (`Board.read`). Tests feed
/// serial bytes with `feed_serial` and complete tickets with
/// `Vm::complete_host`.
pub struct Board {
    state: Rc<RefCell<BoardState>>,
    create: Box<dyn Fn(Vec<HostValue>) -> Result<HostCall, &'static str>>,
    bump: Box<dyn Fn(Vec<HostValue>) -> Result<HostCall, &'static str>>,
    current: Box<dyn Fn(Vec<HostValue>) -> Result<HostCall, &'static str>>,
    read: Box<dyn Fn(Vec<HostValue>) -> Result<HostCall, &'static str>>,
    total: Box<dyn Fn(Vec<HostValue>) -> Result<HostCall, &'static str>>,
}

fn counter(
    state: &Rc<RefCell<BoardState>>,
    args: &[HostValue],
) -> Result<(u64, usize), &'static str> {
    let [HostValue::Resource(id)] = args else {
        return Err("expected a counter");
    };
    let index = usize::try_from(*id).map_err(|_| "unknown counter")?;
    state
        .borrow()
        .counters
        .get(index)
        .map(|_| (*id, index))
        .ok_or("unknown counter")
}

impl Default for Board {
    fn default() -> Self {
        Self::new()
    }
}

impl Board {
    pub fn new() -> Self {
        let state = Rc::new(RefCell::new(BoardState::default()));
        let create_state = state.clone();
        let bump_state = state.clone();
        let current_state = state.clone();
        let read_state = state.clone();
        Self {
            state,
            create: Box::new(move |_| {
                let mut board = create_state.borrow_mut();
                let id = u64::try_from(board.counters.len()).map_err(|_| "too many counters")?;
                board.counters.push(0);
                Ok(HostCall::Done(HostValue::Resource(id)))
            }),
            bump: Box::new(move |args| {
                let [HostValue::Resource(_), HostValue::Int(by)] = args.as_slice() else {
                    return Err("expected a counter and an increment");
                };
                let (_, index) = counter(&bump_state, &args[..1])?;
                let mut board = bump_state.borrow_mut();
                let slot = board.counters.get_mut(index).ok_or("unknown counter")?;
                *slot = slot.checked_add(*by).ok_or("counter overflow")?;
                Ok(HostCall::Done(HostValue::Int(*slot)))
            }),
            current: Box::new(move |args| {
                let (_, index) = counter(&current_state, &args)?;
                let board = current_state.borrow();
                let value = *board.counters.get(index).ok_or("unknown counter")?;
                Ok(HostCall::Done(HostValue::Int(value)))
            }),
            read: Box::new(move |args| {
                let [HostValue::Int(n)] = args.as_slice() else {
                    return Err("expected a byte count");
                };
                let want = usize::try_from(*n).map_err(|_| "bad byte count")?;
                let mut board = read_state.borrow_mut();
                if board.serial.len() >= want {
                    let bytes: Vec<u8> = board.serial.drain(..want).collect();
                    return Ok(HostCall::Done(HostValue::Bytes(bytes)));
                }
                let ticket = board.next_ticket;
                board.next_ticket = board.next_ticket.saturating_add(1);
                board.pending.push(ticket);
                Ok(HostCall::Pending(ticket))
            }),
            total: Box::new(move |args| {
                let [HostValue::Bytes(bytes)] = args.as_slice() else {
                    return Err("expected bytes");
                };
                let total = bytes.iter().fold(0i64, |sum, byte| sum + i64::from(*byte));
                Ok(HostCall::Done(HostValue::Int(total)))
            }),
        }
    }

    pub fn functions(&self) -> [HostFunction<'_>; 5] {
        static RESOURCE: HostType = HostType::Resource("Counter");
        static BUMP_PARAMS: [HostType; 2] = [HostType::Resource("Counter"), HostType::Int];
        static ONE_RESOURCE: [HostType; 1] = [HostType::Resource("Counter")];
        static READ_PARAMS: [HostType; 1] = [HostType::Int];
        static TOTAL_PARAMS: [HostType; 1] = [HostType::Bytes];
        [
            HostFunction {
                key: "Board.create",
                params: &[],
                returns: HostReturn::Value(RESOURCE),
                call: &*self.create,
            },
            HostFunction {
                key: "Board.bump",
                params: &BUMP_PARAMS,
                returns: HostReturn::Value(HostType::Int),
                call: &*self.bump,
            },
            HostFunction {
                key: "Board.current",
                params: &ONE_RESOURCE,
                returns: HostReturn::Value(HostType::Int),
                call: &*self.current,
            },
            HostFunction {
                key: "Board.read",
                params: &READ_PARAMS,
                returns: HostReturn::Value(HostType::Bytes),
                call: &*self.read,
            },
            HostFunction {
                key: "Board.total",
                params: &TOTAL_PARAMS,
                returns: HostReturn::Value(HostType::Int),
                call: &*self.total,
            },
        ]
    }

    /// Bytes the serial read will find.
    pub fn feed_serial(&self, bytes: &[u8]) {
        self.state.borrow_mut().serial.extend(bytes);
    }

    /// Pops up to `n` fed bytes; the value a test completes a read with.
    pub fn take_serial(&self, n: usize) -> Vec<u8> {
        let mut board = self.state.borrow_mut();
        let n = n.min(board.serial.len());
        board.serial.drain(..n).collect()
    }

    /// The oldest ticket a parked read is waiting on, removed from the list.
    pub fn take_pending(&self) -> Option<u64> {
        let mut board = self.state.borrow_mut();
        if board.pending.is_empty() {
            None
        } else {
            Some(board.pending.remove(0))
        }
    }
}

impl Clock for FakeHost {
    fn now_ns(&self) -> u64 {
        self.now_ns
    }

    fn coarse(&self) -> Option<CoarseClock> {
        self.coarse
    }

    fn wall_ms(&self) -> Option<i64> {
        self.wall_ms
    }
}

impl Memory for FakeHost {
    fn available(&self) -> usize {
        Counting::available()
    }
}

impl Console for FakeHost {
    fn write_stdout(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
        if let Some((after, error)) = &mut self.stdout_fail {
            if *after == 0 {
                return Err(*error);
            }
            *after -= 1;
        }
        Counting::without_limit(|| self.stdout.extend_from_slice(bytes));
        Ok(())
    }

    fn flush_stdout(&mut self) -> Result<(), WriteError> {
        self.flushes += 1;
        Ok(())
    }

    fn write_notice(&mut self, bytes: &[u8]) {
        Counting::without_limit(|| self.notices.push(bytes.to_vec()));
        let _ = self.write_stderr(bytes);
    }

    fn write_stderr(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
        if let Some((after, error)) = &mut self.stderr_fail {
            if *after == 0 {
                return Err(*error);
            }
            *after -= 1;
        }
        Counting::without_limit(|| self.stderr.extend_from_slice(bytes));
        Ok(())
    }

    fn read_stdin(&mut self, buf: &mut [u8]) -> StdinRead {
        assert!(!buf.is_empty(), "the Console contract: buf is not empty");
        loop {
            match self.stdin.front_mut() {
                None | Some(StdinEvent::Eof) => return StdinRead::Eof,
                Some(StdinEvent::EofOnce) => {
                    self.stdin.pop_front();
                    return StdinRead::Eof;
                }
                Some(StdinEvent::Pending) => {
                    self.stdin.pop_front();
                    return StdinRead::Pending;
                }
                Some(StdinEvent::Chunk(chunk)) => {
                    let n = chunk.len().min(buf.len());
                    let Some(len) = NonZeroUsize::new(n) else {
                        self.stdin.pop_front();
                        continue;
                    };
                    buf[..n].copy_from_slice(&chunk[..n]);
                    chunk.drain(..n);
                    return StdinRead::Bytes(len);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(n: usize) -> StdinRead {
        StdinRead::Bytes(NonZeroUsize::new(n).unwrap())
    }

    #[test]
    fn the_clock_moves_only_by_wait_for_and_never_back() {
        let mut host = FakeHost::new();
        host.wait_for(Some(9));
        host.wait_for(Some(3));
        host.wait_for(None);
        assert_eq!(host.now_ns(), 9);
    }

    #[test]
    #[should_panic(expected = "waited 2 times")]
    fn a_vm_that_waits_forever_fails_the_test() {
        let mut host = FakeHost::new().with_max_waits(2);
        (0..3).for_each(|_| host.wait_for(None));
    }

    #[test]
    fn stdin_follows_its_script_then_eof_and_output_is_captured() {
        let script = vec![
            StdinEvent::Chunk(b"abc".to_vec()),
            StdinEvent::Pending,
            StdinEvent::Chunk(b"d".to_vec()),
        ];
        let mut host = FakeHost::new().with_stdin_script(script);
        let mut buf = [0u8; 2];
        assert_eq!(host.read_stdin(&mut buf), bytes(2));
        assert_eq!(host.read_stdin(&mut buf), bytes(1));
        assert_eq!(host.read_stdin(&mut buf), StdinRead::Pending);
        assert_eq!(host.read_stdin(&mut buf), bytes(1));
        assert_eq!(host.read_stdin(&mut buf), StdinRead::Eof);
        host.write_stdout(b"out").unwrap();
        host.write_stderr(b"err").unwrap();
        assert_eq!((host.stdout(), host.stderr()), (&b"out"[..], &b"err"[..]));
    }
}
