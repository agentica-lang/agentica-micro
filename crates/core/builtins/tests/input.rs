#![allow(
    clippy::disallowed_types,
    reason = "the test host queues scripted input events"
)]
#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
//! `IO.gets!`, `IO.read` and `IO.eof?` on a host that gives its input in
//! pieces, and says `Pending` between them. The rows are
//! `fixtures/builtins/input.tsv` (written by `input_peer.py` from Python's
//! `splitlines` and `decode(errors="replace")`); the result must not depend on
//! how the bytes arrive.

use std::collections::VecDeque;
use std::num::NonZeroUsize;

use micro_builtins::{Env, Outcome, Stdin, link};
use micro_ports::{Clock, Console, Memory, StdinRead, WriteError};
use micro_value::Value;

#[derive(Clone)]
enum Event {
    Bytes(Vec<u8>),
    Pending,
    Eof,
    Failed,
}

/// What the host gives, in order, then the end of input again and again.
struct Host {
    script: VecDeque<Event>,
    reads: usize,
}

impl Host {
    /// The bytes cut in pieces of `size`, with `Pending` before each when
    /// `pending`, and before the end.
    fn new(data: &[u8], size: usize, pending: bool) -> Self {
        let mut script = VecDeque::new();
        for piece in data.chunks(size) {
            if pending {
                script.push_back(Event::Pending);
            }
            script.push_back(Event::Bytes(piece.to_vec()));
        }
        if pending {
            script.push_back(Event::Pending);
        }
        Self { script, reads: 0 }
    }
}

impl Clock for Host {
    fn now_ns(&self) -> u64 {
        0
    }
}

impl Memory for Host {
    fn available(&self) -> usize {
        usize::MAX
    }
}

impl Console for Host {
    fn write_stdout(&mut self, _: &[u8]) -> Result<(), WriteError> {
        Ok(())
    }

    fn write_stderr(&mut self, _: &[u8]) -> Result<(), WriteError> {
        Ok(())
    }

    fn read_stdin(&mut self, buf: &mut [u8]) -> StdinRead {
        self.reads += 1;
        match self.script.pop_front() {
            None => StdinRead::Eof,
            Some(Event::Pending) => StdinRead::Pending,
            Some(Event::Eof) => StdinRead::Eof,
            Some(Event::Failed) => StdinRead::Failed,
            Some(Event::Bytes(mut bytes)) => {
                let n = bytes.len().min(buf.len());
                buf[..n].copy_from_slice(&bytes[..n]);
                if n < bytes.len() {
                    self.script.push_front(Event::Bytes(bytes.split_off(n)));
                }
                StdinRead::Bytes(NonZeroUsize::new(n).unwrap())
            }
        }
    }
}

/// The call, run again after each `Wait` as the VM does.
fn call(key: &str, stdin: &mut Stdin, host: &mut Host) -> Result<Value, String> {
    let entry = link(key, 0).unwrap();
    for _ in 0..1_000_000 {
        match entry.call(
            &[],
            host,
            &mut Env {
                program_name: "",
                stdin,
                cursor: &mut micro_value::TextCursor::default(),
            },
        ) {
            Outcome::Wait => {}
            Outcome::Done(value) => return Ok(value),
            Outcome::Fail(code) => return Err(code.as_str().to_string()),
            Outcome::FailAt(code, offset) => return Err(format!("{}@{offset}", code.as_str())),
            other => panic!("{key}: {other:?}"),
        }
    }
    panic!("{key} waits for ever");
}

fn hex(s: &str) -> String {
    if s.is_empty() {
        return "-".to_string();
    }
    s.bytes().map(|b| format!("{b:02x}")).collect()
}

fn bytes(hex: &str) -> Vec<u8> {
    if hex == "-" {
        return vec![];
    }
    hex.as_bytes()
        .chunks(2)
        .map(|p| u8::from_str_radix(std::str::from_utf8(p).unwrap(), 16).unwrap())
        .collect()
}

/// Every line up to the end of input, then two more calls that must fail too.
fn all_lines(stdin: &mut Stdin, host: &mut Host) -> Vec<String> {
    let mut lines = vec![];
    loop {
        match call("IO.gets!", stdin, host) {
            Ok(v) => lines.push(v.as_str().unwrap().to_string()),
            Err(e) => {
                assert_eq!(e, "RUNTIME-END-OF-INPUT@0");
                break;
            }
        }
    }
    for _ in 0..2 {
        assert_eq!(
            call("IO.gets!", stdin, host).unwrap_err(),
            "RUNTIME-END-OF-INPUT@0"
        );
        assert!(call("IO.eof?", stdin, host).unwrap().as_bool().unwrap());
    }
    lines
}

#[test]
fn the_rows_agree_with_the_python_peer_however_the_bytes_arrive() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../fixtures/builtins/input.tsv");
    let file = std::fs::read_to_string(path).unwrap();
    let mut rows = 0;
    for line in file.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split('\t').collect();
        let data = bytes(f[1]);
        let want: Vec<String> = if f[2] == "-" {
            vec![]
        } else {
            f[2].split(',')
                .map(|l| if l == "_" { "-" } else { l }.to_string())
                .collect()
        };
        for size in [1, 2, 3, 4096, usize::MAX] {
            for pending in [false, true] {
                let new = || Host::new(&data, size.min(data.len().max(1)), pending);
                let mut stdin = Stdin::default();
                let got = all_lines(&mut stdin, &mut new());
                assert_eq!(
                    got.iter().map(|l| hex(l)).collect::<Vec<_>>(),
                    want,
                    "{line} {size} {pending}"
                );

                let mut host = new();
                let mut stdin = Stdin::default();
                let all = call("IO.read", &mut stdin, &mut host).unwrap();
                assert_eq!(hex(all.as_str().unwrap()), f[3], "{line} {size} {pending}");
                assert_eq!(
                    hex(call("IO.read", &mut stdin, &mut host)
                        .unwrap()
                        .as_str()
                        .unwrap()),
                    "-"
                );
                assert!(
                    call("IO.eof?", &mut stdin, &mut host)
                        .unwrap()
                        .as_bool()
                        .unwrap()
                );

                let mut host = new();
                let mut stdin = Stdin::default();
                for _ in 0..2 {
                    let at_end = call("IO.eof?", &mut stdin, &mut host).unwrap();
                    assert_eq!(at_end.as_bool(), Some(data.is_empty()));
                }
                if !data.is_empty() {
                    call("IO.gets!", &mut stdin, &mut host).unwrap();
                    let rest = call("IO.read", &mut stdin, &mut host).unwrap();
                    assert_eq!(hex(rest.as_str().unwrap()), f[4], "{line} {size} {pending}");
                }
            }
        }
        rows += 1;
    }
    assert_eq!(rows, 36);
}

/// A line longer than a read and than the buffer's first size, a lone `\r` at
/// the end of a read, and a long run of lines.
#[test]
fn long_lines_and_endings_that_straddle_reads() {
    let long = "x".repeat(1_500_000);
    let mut data = long.clone().into_bytes();
    data.extend_from_slice(b"\r\n");
    data.extend_from_slice(b"y".repeat(4095).as_slice());
    data.extend_from_slice(b"\r");
    data.extend_from_slice(b"\nz\n");
    let mut stdin = Stdin::default();
    let mut host = Host::new(&data, 4096, true);
    let lines = all_lines(&mut stdin, &mut host);
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0], long);
    assert_eq!(lines[1], "y".repeat(4095));
    assert_eq!(lines[2], "z");

    let many: Vec<u8> = (0..20_000)
        .flat_map(|i| format!("{i}\r\n").into_bytes())
        .collect();
    let mut stdin = Stdin::default();
    let lines = all_lines(&mut stdin, &mut Host::new(&many, 5000, false));
    assert_eq!(lines.len(), 20_000);
    assert_eq!(lines[19_999], "19999");
}

/// An input the host never ends is waited for, not spun on: one read for each
/// `Wait`, and the buffer keeps what came.
#[test]
fn a_call_that_waits_keeps_the_bytes_read() {
    let entry = link("IO.gets!", 0).unwrap();
    let mut stdin = Stdin::default();
    let mut host = Host::new(b"ab", 1, true);
    let mut waits = 0;
    let line = loop {
        match entry.call(
            &[],
            &mut host,
            &mut Env {
                program_name: "",
                stdin: &mut stdin,
                cursor: &mut micro_value::TextCursor::default(),
            },
        ) {
            Outcome::Wait => waits += 1,
            Outcome::Done(v) => break v,
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(line.as_str(), Some("ab"));
    assert_eq!((waits, host.reads), (3, 6));
}

/// An end of input that a reader saw is seen by the next reader too, even if
/// the host (a terminal) would give more: the line that ended at it, then the
/// end again, and only then the new bytes.
#[test]
fn an_end_of_input_that_was_seen_is_seen_again() {
    let mut host = Host {
        script: VecDeque::from([
            Event::Bytes(b"a\r".to_vec()),
            Event::Eof,
            Event::Bytes(b"b\n".to_vec()),
        ]),
        reads: 0,
    };
    let mut stdin = Stdin::default();
    assert_eq!(
        call("IO.gets!", &mut stdin, &mut host).unwrap().as_str(),
        Some("a")
    );
    assert_eq!(
        call("IO.gets!", &mut stdin, &mut host).unwrap_err(),
        "RUNTIME-END-OF-INPUT@0"
    );
    assert_eq!(
        call("IO.gets!", &mut stdin, &mut host).unwrap().as_str(),
        Some("b")
    );

    let mut host = Host {
        script: VecDeque::from([Event::Eof, Event::Bytes(b"a\n".to_vec())]),
        reads: 0,
    };
    let mut stdin = Stdin::default();
    assert!(
        call("IO.eof?", &mut stdin, &mut host)
            .unwrap()
            .as_bool()
            .unwrap()
    );
    assert_eq!(
        call("IO.gets!", &mut stdin, &mut host).unwrap_err(),
        "RUNTIME-END-OF-INPUT@0"
    );
    assert_eq!(
        call("IO.gets!", &mut stdin, &mut host).unwrap().as_str(),
        Some("a")
    );
}

/// An end of input that no line ended at is not remembered: what comes after
/// it is read as new input.
#[test]
fn an_end_without_a_pending_line_is_not_seen_again() {
    let script = |events: [Event; 3]| Host {
        script: VecDeque::from(events),
        reads: 0,
    };
    let mut host = script([
        Event::Bytes(b"a".to_vec()),
        Event::Eof,
        Event::Bytes(b"b\n".to_vec()),
    ]);
    let mut stdin = Stdin::default();
    for want in ["a", "b"] {
        let line = call("IO.gets!", &mut stdin, &mut host).unwrap();
        assert_eq!(line.as_str(), Some(want));
    }

    let mut host = script([Event::Eof, Event::Bytes(b"b\n".to_vec()), Event::Eof]);
    let mut stdin = Stdin::default();
    assert_eq!(
        call("IO.gets!", &mut stdin, &mut host).unwrap_err(),
        "RUNTIME-END-OF-INPUT@0"
    );
    let line = call("IO.gets!", &mut stdin, &mut host).unwrap();
    assert_eq!(line.as_str(), Some("b"));
}

#[test]
fn a_failed_read_is_an_internal_error_at_span_zero() {
    for key in ["IO.gets!", "IO.read", "IO.eof?"] {
        let mut host = Host {
            script: VecDeque::from([Event::Failed]),
            reads: 0,
        };
        let mut stdin = Stdin::default();
        assert_eq!(
            call(key, &mut stdin, &mut host).unwrap_err(),
            "RUNTIME-INTERNAL",
            "{key}"
        );
    }
}
