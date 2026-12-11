//! Standard input: `IO.gets!`, `IO.read` and `IO.eof?` share one buffer, as in
//! `vm/input.c`. A line ends at `\n`, `\r` or `\r\n` and is returned without
//! it; the text of a line is decoded with one U+FFFD for each maximal invalid
//! sequence. Nothing blocks: when the host has no data yet the call is
//! `Outcome::Wait` and runs again, from the buffer, when the host has some.

use alloc::string::String;
use alloc::vec::Vec;

use micro_diag::Code;
use micro_ports::{Console, StdinRead};
use micro_value::Value;

use crate::{HEAP, Outcome, WRONG};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    Gets,
    GetsBang,
    Read,
    Eof,
}

pub(crate) fn link(key: &str, arity: u32) -> Option<Input> {
    Some(match (key, arity) {
        ("IO.gets", 0) => Input::Gets,
        ("IO.gets!", 0) => Input::GetsBang,
        ("IO.read", 0) => Input::Read,
        ("IO.eof?", 0) => Input::Eof,
        _ => return None,
    })
}

const END_OF_INPUT: Outcome = Outcome::FailAt(Code::RuntimeEndOfInput, 0);
const CHUNK: usize = 4096;
const SHRINK: usize = 1 << 20;

/// What one read of the host gave.
enum Fill {
    Data,
    Eof,
}

/// The bytes read and not yet consumed, `buf[start..]`.
#[derive(Debug, Default)]
pub struct Stdin {
    buf: Vec<u8>,
    start: usize,
    /// How many bytes of the pending line hold no terminator.
    scanned: usize,
    /// An end of input that a reader saw and the next one must see again, as
    /// a terminal that could give more would not.
    pending_eof: bool,
    terminal: u64,
    terminal_failed: bool,
    seen: u64,
}

impl Stdin {
    pub fn poll(&mut self, host: &mut impl Console) -> Result<bool, Code> {
        let failed = match self.read_chunk(host) {
            Ok(Fill::Data) => return Ok(true),
            Ok(Fill::Eof) => false,
            Err(Outcome::Wait) => return Ok(false),
            Err(Outcome::Fail(_)) => true,
            Err(Outcome::FailAt(code, _)) => return Err(code),
            Err(_) => return Err(Code::RuntimeInternal),
        };
        self.terminal = self.terminal.wrapping_add(1);
        self.terminal_failed = failed;
        Ok(true)
    }

    pub fn terminal_count(&self) -> u64 {
        self.terminal
    }

    pub fn swap_reader(&mut self, seen: &mut u64) {
        core::mem::swap(&mut self.seen, seen);
    }

    fn fill(&mut self, host: &mut impl Console) -> Result<Fill, Outcome> {
        if core::mem::take(&mut self.pending_eof) {
            return Ok(Fill::Eof);
        }
        if self.seen != self.terminal {
            self.seen = self.terminal;
            return if self.terminal_failed {
                Err(Outcome::Fail(Code::RuntimeInternal))
            } else {
                Ok(Fill::Eof)
            };
        }
        self.read_chunk(host)
    }

    fn read_chunk(&mut self, host: &mut impl Console) -> Result<Fill, Outcome> {
        self.buf.try_reserve(CHUNK).map_err(|_| HEAP)?;
        let len = self.buf.len();
        self.buf.resize(len.saturating_add(CHUNK), 0);
        let read = host.read_stdin(self.buf.get_mut(len..).ok_or(WRONG)?);
        let got = match read {
            StdinRead::Bytes(n) => n.get().min(CHUNK),
            _ => 0,
        };
        self.buf.truncate(len.saturating_add(got));
        match read {
            StdinRead::Bytes(_) => Ok(Fill::Data),
            StdinRead::Eof => Ok(Fill::Eof),
            StdinRead::Pending => Err(Outcome::Wait),
            StdinRead::Failed => Err(Outcome::Fail(Code::RuntimeInternal)),
        }
    }

    /// Drops the consumed bytes. Called once per operation, before any index
    /// into `buf` is taken, never between a scan and its use.
    fn compact(&mut self) {
        if self.start == self.buf.len() {
            if self.buf.capacity() > SHRINK {
                self.buf = Vec::new();
            } else {
                self.buf.clear();
            }
            self.start = 0;
            self.scanned = 0;
        } else if self.start >= CHUNK && self.start >= self.buf.len() / 2 {
            self.buf.drain(..self.start);
            self.start = 0;
        }
    }

    fn pending(&self) -> &[u8] {
        self.buf.get(self.start..).unwrap_or_default()
    }

    fn consume(&mut self, to: usize) {
        self.start = to;
        self.scanned = 0;
    }

    /// The next line, or `None` at the end of input.
    fn line(&mut self, host: &mut impl Console) -> Result<Option<String>, Outcome> {
        self.compact();
        loop {
            let from = self.start.saturating_add(self.scanned);
            let end = self.buf.len();
            let found = self
                .buf
                .get(from..end)
                .and_then(|rest| rest.iter().position(|b| matches!(b, b'\n' | b'\r')))
                .map(|offset| from.saturating_add(offset));
            let Some(at) = found else {
                self.scanned = end.saturating_sub(self.start);
                match self.fill(host)? {
                    Fill::Data => continue,
                    Fill::Eof if self.start == self.buf.len() => return Ok(None),
                    Fill::Eof => {
                        let text = decode(self.pending())?;
                        self.consume(end);
                        return Ok(Some(text));
                    }
                }
            };
            let cr = self.buf.get(at) == Some(&b'\r');
            if cr && at.saturating_add(1) == end {
                self.scanned = at.saturating_sub(self.start);
                match self.fill(host)? {
                    Fill::Data => continue,
                    Fill::Eof => self.pending_eof = true,
                }
            }
            let text = decode(self.buf.get(self.start..at).ok_or(WRONG)?)?;
            let mut next = at.saturating_add(1);
            if cr && self.buf.get(next) == Some(&b'\n') {
                next = next.saturating_add(1);
            }
            self.consume(next);
            return Ok(Some(text));
        }
    }

    fn read_all(&mut self, host: &mut impl Console) -> Result<String, Outcome> {
        self.compact();
        while let Fill::Data = self.fill(host)? {}
        let text = decode(self.pending())?;
        self.consume(self.buf.len());
        Ok(text)
    }

    fn at_end(&mut self, host: &mut impl Console) -> Result<bool, Outcome> {
        self.compact();
        if self.start < self.buf.len() {
            return Ok(false);
        }
        Ok(match self.fill(host)? {
            Fill::Data => false,
            Fill::Eof => {
                self.pending_eof = true;
                true
            }
        })
    }
}

/// The bytes as text, each maximal invalid sequence replaced by one U+FFFD.
/// The size is known first, so a heap that cannot hold it is a failure.
fn decode(bytes: &[u8]) -> Result<String, Outcome> {
    let size = bytes
        .utf8_chunks()
        .map(|c| {
            c.valid()
                .len()
                .saturating_add(if c.invalid().is_empty() { 0 } else { 3 })
        })
        .fold(0_usize, usize::saturating_add);
    let mut out = String::new();
    out.try_reserve_exact(size).map_err(|_| HEAP)?;
    for chunk in bytes.utf8_chunks() {
        out.push_str(chunk.valid());
        if !chunk.invalid().is_empty() {
            out.push('\u{fffd}');
        }
    }
    Ok(out)
}

pub(crate) fn call(entry: Input, host: &mut impl Console, stdin: &mut Stdin) -> Outcome {
    let result = match entry {
        Input::Gets => stdin.line(host).and_then(|line| match line {
            Some(text) => Value::try_owned_string(text)
                .and_then(|value| Value::try_result(true, value))
                .map_err(|_| HEAP),
            None => Err(Value::try_string("IO.gets reached the end of input")
                .map_or(HEAP, |msg| Outcome::ErrorResult("io.eof", msg))),
        }),
        Input::GetsBang => stdin.line(host).and_then(|line| match line {
            Some(text) => Value::try_owned_string(text).map_err(|_| HEAP),
            None => Err(END_OF_INPUT),
        }),
        Input::Read => stdin
            .read_all(host)
            .and_then(|text| Value::try_owned_string(text).map_err(|_| HEAP)),
        Input::Eof => stdin.at_end(host).map(Value::bool),
    };
    result.map_or_else(|outcome| outcome, Outcome::Done)
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, clippy::disallowed_macros)]
mod tests {
    use super::*;

    #[test]
    fn a_big_buffer_is_dropped_when_it_empties() {
        let mut stdin = Stdin::default();
        stdin.buf.resize(1_500_000, b'x');
        stdin.start = stdin.buf.len();
        stdin.compact();
        assert_eq!(stdin.buf.capacity(), 0);
    }
}
