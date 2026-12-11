use micro_diag::Code;
use micro_ports::Clock;
use micro_value::Value;

use crate::{Outcome, WRONG};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Time {
    NowMs,
    MonotonicMs,
    MonotonicNs,
}

pub fn link(key: &str, arity: u32) -> Option<Time> {
    match (key, arity) {
        ("Time.now_ms", 0) => Some(Time::NowMs),
        ("Time.monotonic_ms", 0) => Some(Time::MonotonicMs),
        ("Time.monotonic_ns", 0) => Some(Time::MonotonicNs),
        _ => None,
    }
}

pub fn call<C: Clock>(entry: Time, clock: &C, args: &[Value]) -> Outcome {
    if !args.is_empty() {
        return WRONG;
    }
    match entry {
        Time::NowMs => match clock.wall_ms() {
            Some(ms) => Outcome::Done(Value::int(ms)),
            None => Outcome::FailAt(Code::RuntimeInternal, 0),
        },
        Time::MonotonicMs => match i64::try_from(clock.now_ns() / 1_000_000) {
            Ok(ms) => Outcome::Done(Value::int(ms)),
            Err(_) => Outcome::FailAt(Code::RuntimeInternal, 0),
        },
        Time::MonotonicNs => match i64::try_from(clock.now_ns()) {
            Ok(ns) => Outcome::Done(Value::int(ns)),
            Err(_) => Outcome::FailAt(Code::RuntimeInternal, 0),
        },
    }
}
