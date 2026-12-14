//! The builtins that call a function value for each item or each number
//! (18.4.5): `List.map`, `filter`, `each`, `any?`, `all?`, `reduce`,
//! `sort_by`, `Range.each`, `Int.times`, `upto` and `downto`. They never call
//! the interpreter. `call` returns the machine of the run, the interpreter
//! keeps it on its own stack (a native frame), and `resume` is asked for the
//! next call of the function until it says `Done`. So a callback that maps
//! again grows the interpreter's stacks, never the stack of the host.

use alloc::vec::Vec;

use micro_value::{List, Value};

use crate::sort::sort_by_keys;
use crate::{HEAP, Outcome, WRONG};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Nat {
    Map,
    Filter,
    Each,
    Any,
    All,
    Reduce,
    SortBy,
    RangeEach,
    Times,
    Upto,
    Downto,
}

pub(crate) fn link(key: &str, arity: u32) -> Option<Nat> {
    Some(match (key, arity) {
        ("List.map", 2) => Nat::Map,
        ("List.filter", 2) => Nat::Filter,
        ("List.each", 2) => Nat::Each,
        ("List.any?", 2) => Nat::Any,
        ("List.all?", 2) => Nat::All,
        ("List.reduce", 3) => Nat::Reduce,
        ("List.sort_by", 2) => Nat::SortBy,
        ("Range.each", 2) => Nat::RangeEach,
        ("Int.times", 2) => Nat::Times,
        ("Int.upto", 3) => Nat::Upto,
        ("Int.downto", 3) => Nat::Downto,
        _ => return None,
    })
}

/// What the interpreter does next for a native frame.
#[derive(Debug)]
pub enum Next {
    /// Call `function` with `acc` (when there is one: `reduce`) and `arg`;
    /// `step` charges a step first (the counting loops do, as the C VM's do;
    /// the list ones charge a turn unit per callback).
    Call {
        function: Value,
        acc: Option<Value>,
        arg: Value,
        step: bool,
    },
    /// The builtin returns this value.
    Done(Value),
}

/// What the machine walks: a list and the next index, or the numbers of a
/// counting loop (the next, the last, and whether there is one left; program
/// values, 64 bits whatever the target).
#[derive(Debug)]
enum Run {
    List { list: Value, at: usize },
    Count { cur: i64, last: i64, more: bool },
}

/// The state of one run of a native builtin.
#[derive(Debug)]
pub struct Machine {
    kind: Nat,
    function: Value,
    run: Run,
    /// The running value of `reduce` (it is out of the machine while the
    /// function has it) or the item that `filter` is asking about.
    held: Value,
    /// The results of `map`, the items that `filter` keeps, the keys of
    /// `sort_by`.
    kept: Vec<Value>,
}

fn function_of(v: &Value) -> Result<(), Outcome> {
    v.as_function().map(|_| ()).ok_or(WRONG)
}

impl Machine {
    /// Drops the program values the machine holds, at the end of a run;
    /// the machine never runs again.
    pub fn release(&mut self) {
        self.function = Value::nil();
        self.held = Value::nil();
        self.kept = Vec::new();
        self.run = Run::Count {
            cur: 0,
            last: 0,
            more: false,
        };
    }

    fn start(kind: Nat, args: &[Value]) -> Result<Self, Outcome> {
        let (subject, function, init) = match (kind, args) {
            (Nat::Reduce, [list, init, function]) => (list, function, init.clone()),
            (Nat::Upto | Nat::Downto, [from, to, function]) => (from, function, to.clone()),
            (Nat::Reduce | Nat::Upto | Nat::Downto, _) => return Err(WRONG),
            (_, [subject, function]) => (subject, function, Value::nil()),
            _ => return Err(WRONG),
        };
        function_of(function)?;
        let mut held = Value::nil();
        let mut kept = Vec::new();
        let run = match kind {
            Nat::Times => {
                let n = subject.as_int().ok_or(WRONG)?;
                Run::Count {
                    cur: 0,
                    last: n.saturating_sub(1),
                    more: n > 0,
                }
            }
            Nat::RangeEach => {
                if !subject.is_range() {
                    return Err(WRONG);
                }
                let (cur, last) = subject.range_bounds().unwrap_or_default();
                Run::Count {
                    cur,
                    last,
                    more: subject.range_bounds().is_some(),
                }
            }
            Nat::Upto | Nat::Downto => {
                let cur = subject.as_int().ok_or(WRONG)?;
                let last = init.as_int().ok_or(WRONG)?;
                Run::Count {
                    cur,
                    last,
                    more: if kind == Nat::Downto {
                        cur >= last
                    } else {
                        cur <= last
                    },
                }
            }
            _ => {
                let len = subject.as_list().ok_or(WRONG)?.len();
                held = init;
                if matches!(kind, Nat::Map | Nat::Filter | Nat::SortBy) {
                    kept.try_reserve_exact(len).map_err(|_| HEAP)?;
                }
                Run::List {
                    list: subject.clone(),
                    at: 0,
                }
            }
        };
        Ok(Self {
            kind,
            function: function.clone(),
            run,
            held,
            kept,
        })
    }

    /// `last` is the result of the function's previous call, `None` the first
    /// time. A result of the wrong kind is `RUNTIME-INTERNAL` at span 0.
    #[allow(
        clippy::disallowed_methods,
        reason = "the kept buffer reserves one result per input item"
    )]
    pub fn resume(&mut self, last: Option<Value>) -> Result<Next, Outcome> {
        let Run::List { list, at } = &mut self.run else {
            return self.count();
        };
        if let Some(got) = last {
            match self.kind {
                Nat::Map | Nat::SortBy => self.kept.push(got),
                Nat::Filter => {
                    if got.as_bool().ok_or(WRONG)? {
                        self.kept
                            .push(core::mem::replace(&mut self.held, Value::nil()));
                    }
                }
                Nat::Any | Nat::All => {
                    if got.as_bool().ok_or(WRONG)? == (self.kind == Nat::Any) {
                        return Ok(Next::Done(got));
                    }
                }
                Nat::Reduce => self.held = got,
                Nat::Each | Nat::RangeEach | Nat::Times | Nat::Upto | Nat::Downto => {}
            }
        }
        let item = list.as_list().and_then(|items| items.get(*at)).cloned();
        let Some(arg) = item else {
            return self.finish();
        };
        *at = at.saturating_add(1);
        if self.kind == Nat::Filter {
            self.held = arg.clone();
        }
        let acc =
            (self.kind == Nat::Reduce).then(|| core::mem::replace(&mut self.held, Value::nil()));
        Ok(Next::Call {
            function: self.function.clone(),
            acc,
            arg,
            step: false,
        })
    }

    fn count(&mut self) -> Result<Next, Outcome> {
        let Run::Count { cur, last, more } = &mut self.run else {
            return Err(WRONG);
        };
        if !*more {
            return Ok(Next::Done(Value::void()));
        }
        let arg = Value::int(*cur);
        *more = *cur != *last;
        if *more {
            let next = if self.kind == Nat::Downto {
                cur.checked_sub(1)
            } else {
                cur.checked_add(1)
            };
            *cur = next.ok_or(WRONG)?;
        }
        Ok(Next::Call {
            function: self.function.clone(),
            acc: None,
            arg,
            step: true,
        })
    }

    pub fn completion_units(&self) -> usize {
        match (&self.kind, &self.run) {
            (Nat::SortBy, Run::List { list, .. }) => crate::cost::sort(crate::cost::units(list)),
            _ => 0,
        }
    }

    fn finish(&mut self) -> Result<Next, Outcome> {
        Ok(Next::Done(match self.kind {
            Nat::Map | Nat::Filter => {
                let kept = core::mem::take(&mut self.kept);
                let list = List::try_build(kept.len(), kept.into_iter()).map_err(|_| HEAP)?;
                Value::try_list(list).map_err(|_| HEAP)?
            }
            Nat::SortBy => {
                let Run::List { list, .. } = &self.run else {
                    return Err(WRONG);
                };
                sort_by_keys(list, &core::mem::take(&mut self.kept))?
            }
            Nat::Any => Value::bool(false),
            Nat::All => Value::bool(true),
            Nat::Reduce => core::mem::replace(&mut self.held, Value::nil()),
            Nat::Each | Nat::RangeEach | Nat::Times | Nat::Upto | Nat::Downto => Value::void(),
        }))
    }
}

pub(crate) fn call(entry: Nat, args: &[Value]) -> Outcome {
    Machine::start(entry, args).map_or_else(|outcome| outcome, Outcome::Start)
}
