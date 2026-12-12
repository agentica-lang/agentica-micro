use std::collections::VecDeque;
use std::num::NonZeroUsize;

use micro_ports::{Clock, CoarseClock, Console, Memory, StdinRead, WriteError};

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
            call: &|mut args| args.pop().ok_or("missing argument"),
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
