use std::collections::VecDeque;
use std::num::NonZeroUsize;

use micro_ports::{Clock, Console, StdinRead, WriteError};

/// What the next `read_stdin` finds. Once the script is used up, stdin is at EOF.
pub enum StdinEvent {
    Chunk(Vec<u8>),
    /// One read finds no data.
    Pending,
    Eof,
}

/// An in-memory host. Time moves only when a test moves it, so no test sleeps.
#[derive(Default)]
pub struct FakeHost {
    now_ns: u64,
    stdin: VecDeque<StdinEvent>,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    stdout_closed: bool,
}

impl FakeHost {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_stdin(self, bytes: &[u8]) -> Self {
        self.with_stdin_script(vec![StdinEvent::Chunk(bytes.to_vec())])
    }

    pub fn with_stdin_script(mut self, script: Vec<StdinEvent>) -> Self {
        self.stdin = script.into();
        self
    }

    /// Every write to stdout fails, like a closed pipe.
    pub fn with_closed_stdout(mut self) -> Self {
        self.stdout_closed = true;
        self
    }

    pub fn advance_to(&mut self, ns: u64) {
        self.now_ns = self.now_ns.max(ns);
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
}

impl Console for FakeHost {
    fn write_stdout(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
        if self.stdout_closed {
            return Err(WriteError);
        }
        self.stdout.extend_from_slice(bytes);
        Ok(())
    }

    fn write_stderr(&mut self, bytes: &[u8]) -> Result<(), WriteError> {
        self.stderr.extend_from_slice(bytes);
        Ok(())
    }

    fn read_stdin(&mut self, buf: &mut [u8]) -> StdinRead {
        assert!(!buf.is_empty(), "the Console contract: buf is not empty");
        loop {
            match self.stdin.front_mut() {
                None | Some(StdinEvent::Eof) => return StdinRead::Eof,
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
    fn time_moves_only_when_told_and_never_back() {
        let mut host = FakeHost::new();
        assert_eq!(host.now_ns(), 0);
        host.advance_to(5);
        host.advance_to(3);
        assert_eq!(host.now_ns(), 5);
    }

    #[test]
    fn captures_output() {
        let mut host = FakeHost::new();
        host.write_stdout(b"out").unwrap();
        host.write_stderr(b"err").unwrap();
        assert_eq!((host.stdout(), host.stderr()), (&b"out"[..], &b"err"[..]));
    }

    #[test]
    fn a_closed_stdout_fails_the_write() {
        let mut host = FakeHost::new().with_closed_stdout();
        assert_eq!(host.write_stdout(b"x"), Err(WriteError));
        assert!(host.stdout().is_empty());
    }

    #[test]
    fn stdin_follows_its_script_then_eof() {
        let mut host = FakeHost::new().with_stdin_script(vec![
            StdinEvent::Chunk(b"abc".to_vec()),
            StdinEvent::Pending,
            StdinEvent::Chunk(b"d".to_vec()),
        ]);
        let mut buf = [0u8; 2];
        assert_eq!(host.read_stdin(&mut buf), bytes(2));
        assert_eq!(&buf, b"ab");
        assert_eq!(host.read_stdin(&mut buf), bytes(1));
        assert_eq!(host.read_stdin(&mut buf), StdinRead::Pending);
        assert_eq!(host.read_stdin(&mut buf), bytes(1));
        assert_eq!(host.read_stdin(&mut buf), StdinRead::Eof);
        assert_eq!(host.read_stdin(&mut buf), StdinRead::Eof);
    }
}
