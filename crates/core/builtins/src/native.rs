//! `List.map`, `filter`, `each` and `Int.times`: the builtins that call a
//! function value once for each item (18.4.5). They never call the
//! interpreter. `call` returns the machine of the run, the interpreter keeps
//! it on its own stack (a native frame), and `resume` is asked for the next
//! call of the function until it says `Done`. So a callback that maps again
//! grows the interpreter's stacks, never the stack of the host.

use alloc::vec::Vec;

use micro_value::{List, Value};

use crate::{HEAP, Outcome, WRONG};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Nat {
    Map,
    Filter,
    Each,
    Times,
}

pub(crate) fn link(key: &str, arity: u32) -> Option<Nat> {
    Some(match (key, arity) {
        ("List.map", 2) => Nat::Map,
        ("List.filter", 2) => Nat::Filter,
        ("List.each", 2) => Nat::Each,
        ("Int.times", 2) => Nat::Times,
        _ => return None,
    })
}

/// What the interpreter does next for a native frame.
#[derive(Debug)]
pub enum Next {
    /// Call `function` with `arg`; `step` charges a step first (the counting
    /// loops do, as the C VM's do; the list ones charge no step: the C VM
    /// charges a turn cost for each callback, which comes with the scheduler,
    /// phase 7).
    Call {
        function: Value,
        arg: Value,
        step: bool,
    },
    /// The builtin returns this value.
    Done(Value),
}

/// The state of one run of a native builtin.
#[derive(Debug)]
pub struct Machine {
    kind: Nat,
    function: Value,
    list: Value,
    /// The next item of a list, or the next number of a count: 64 bits, so a
    /// count past the range of a 32-bit `usize` still runs.
    at: u64,
    /// How many calls there are: the length of the list, or the count.
    count: u64,
    /// The item the function is being called with, for `filter`.
    item: Value,
    kept: Vec<Value>,
}

fn function_of(v: &Value) -> Result<(), Outcome> {
    v.as_function().map(|_| ()).ok_or(WRONG)
}

impl Machine {
    fn start(kind: Nat, args: &[Value]) -> Result<Self, Outcome> {
        let [first, function] = args else {
            return Err(WRONG);
        };
        let mut kept = Vec::new();
        let (list, count) = match kind {
            Nat::Times => {
                let n = first.as_int().ok_or(WRONG)?;
                function_of(function)?;
                (Value::nil(), u64::try_from(n).unwrap_or(0))
            }
            _ => {
                let len = first.as_list().ok_or(WRONG)?.len();
                function_of(function)?;
                if matches!(kind, Nat::Map | Nat::Filter) {
                    kept.try_reserve_exact(len).map_err(|_| HEAP)?;
                }
                (first.clone(), u64::try_from(len).map_err(|_| WRONG)?)
            }
        };
        Ok(Self {
            kind,
            function: function.clone(),
            list,
            at: 0,
            count,
            item: Value::nil(),
            kept,
        })
    }

    /// `last` is the result of the function's previous call, `None` the first
    /// time. A result of the wrong kind is `RUNTIME-INTERNAL` at span 0.
    pub fn resume(&mut self, last: Option<Value>) -> Result<Next, Outcome> {
        if let Some(got) = last {
            match self.kind {
                Nat::Map => self.kept.push(got),
                Nat::Filter => {
                    if got.as_bool().ok_or(WRONG)? {
                        self.kept
                            .push(core::mem::replace(&mut self.item, Value::nil()));
                    }
                }
                Nat::Each | Nat::Times => {}
            }
        }
        if self.at >= self.count {
            return self.finish();
        }
        let arg = match self.kind {
            Nat::Times => Value::int(i64::try_from(self.at).map_err(|_| WRONG)?),
            _ => usize::try_from(self.at)
                .ok()
                .zip(self.list.as_list())
                .and_then(|(at, items)| items.get(at))
                .cloned()
                .ok_or(WRONG)?,
        };
        self.at = self.at.saturating_add(1);
        if self.kind == Nat::Filter {
            self.item = arg.clone();
        }
        Ok(Next::Call {
            function: self.function.clone(),
            arg,
            step: self.kind == Nat::Times,
        })
    }

    fn finish(&mut self) -> Result<Next, Outcome> {
        Ok(Next::Done(match self.kind {
            Nat::Map | Nat::Filter => {
                let kept = core::mem::take(&mut self.kept);
                let list = List::try_build(kept.len(), kept.into_iter()).map_err(|_| HEAP)?;
                Value::list(list)
            }
            Nat::Each | Nat::Times => Value::void(),
        }))
    }
}

pub(crate) fn call(entry: Nat, args: &[Value]) -> Outcome {
    Machine::start(entry, args).map_or_else(|outcome| outcome, Outcome::Start)
}
