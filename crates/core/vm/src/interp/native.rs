//! Native frames (18.4.5): the native builtins (`Nat`) call a function value
//! for each item or number. The builtin gives a `Machine`; its frame sits
//! on the frame stack and the machine on `natives`, the callback is an
//! ordinary frame above it, and the return of the callback resumes the
//! machine. Nothing recurses: a callback that maps again stacks one more
//! native frame.

use micro_builtins::{Machine, Next, Outcome};
use micro_diag::Code;

use super::{At, Fault, Flow, Frame, INTERNAL, Turn, Vm, WRONG_TAG};

/// A running machine and the span of the `CALL_BUILTIN` that started it,
/// where its failures are reported whatever instruction runs by then.
#[derive(Debug)]
pub(super) struct Active {
    machine: Machine,
    span: u32,
}

impl Active {
    pub(super) fn release(&mut self) {
        self.machine.release();
    }
}

/// A fault raised from the span of the call: an offset is from that span.
fn at(span: u32, fault: Fault) -> Fault {
    match fault.at {
        At::Offset(n) => Fault {
            code: fault.code,
            at: At::Index(span.saturating_add(n)),
        },
        _ => fault,
    }
}

fn from_outcome(span: u32, outcome: Outcome) -> Fault {
    match outcome {
        Outcome::Fail(code) => Fault { code, at: At::Zero },
        Outcome::FailAt(code, n) => Fault {
            code,
            at: At::Index(span.saturating_add(n)),
        },
        _ => WRONG_TAG,
    }
}

impl Vm<'_> {
    /// The span of the call that started the native frame `frame`.
    pub(super) fn native_span(&self, frame: usize) -> Option<u32> {
        let before = self
            .state
            .frames
            .get(..frame)?
            .iter()
            .filter(|f| f.native)
            .count();
        self.state.natives.get(before).map(|a| a.span)
    }

    /// Pushes the native frame of `machine`, whose window starts at the
    /// absolute register `window`, and runs it to its first call.
    #[allow(
        clippy::disallowed_methods,
        reason = "frame and continuation slots are reserved before pushing"
    )]
    pub(super) fn start_native(
        &mut self,
        machine: Machine,
        window: usize,
        turn: &mut Turn,
        host: &mut impl micro_ports::Host,
    ) -> Result<Flow, Fault> {
        self.state
            .natives
            .try_reserve(1)
            .map_err(|_| Code::RuntimeHeapLimit)?;
        self.state
            .frames
            .try_reserve(1)
            .map_err(|_| Code::RuntimeHeapLimit)?;
        self.state.natives.push(Active {
            machine,
            span: self.state.span,
        });
        self.state.frames.push(Frame {
            function: 0,
            pc: 0,
            base: window,
            result: window,
            floor: self.state.registers.len(),
            native: true,
            tail: false,
        });
        self.resume_native(turn, false, host)
    }

    /// Asks the machine on top for its next call, with the result of the last
    /// one (in the window's first register) when `taking`. A call is pushed
    /// as a frame above the native frame, which returns into its first
    /// register; the end of the run writes the result there.
    pub(super) fn resume_native(
        &mut self,
        turn: &mut Turn,
        taking: bool,
        host: &mut impl micro_ports::Host,
    ) -> Result<Flow, Fault> {
        let frame = *self.state.frames.last().ok_or(INTERNAL)?;
        let last = if taking {
            let slot = self.state.registers.get_mut(frame.base).ok_or(INTERNAL)?;
            Some(core::mem::replace(slot, micro_value::Value::nil()))
        } else {
            None
        };
        let active = self.state.natives.last_mut().ok_or(INTERNAL)?;
        let span = active.span;
        let next = active
            .machine
            .resume(last)
            .map_err(|outcome| from_outcome(span, outcome))?;
        match next {
            Next::Done(value) => {
                turn.charge(active.machine.completion_units());
                self.state.natives.pop();
                self.state.frames.pop();
                *self.state.registers.get_mut(frame.base).ok_or(INTERNAL)? = value;
                self.state.registers.truncate(frame.floor);
                Ok(Flow::Next)
            }
            Next::Call {
                function,
                acc,
                arg,
                step,
            } => {
                let flow = if step {
                    self.step(1, turn, host).map_err(|f| at(span, f))?
                } else if host.available() < super::HEAP_MARGIN {
                    return Err(at(span, Code::RuntimeHeapLimit.into()));
                } else {
                    turn.charge(1);
                    Flow::Next
                };
                let window = frame.base.saturating_add(1);
                let (args, argc) = match acc {
                    Some(acc) => ([acc, arg], 2),
                    None => ([arg, micro_value::Value::nil()], 1),
                };
                self.enter(
                    &function,
                    window,
                    frame.base,
                    argc,
                    args.get(..argc).unwrap_or_default(),
                )
                .map_err(|f| at(span, f))?;
                Ok(flow)
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, clippy::disallowed_macros)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_of_a_machine_is_at_the_span_of_its_call() {
        let at_index = |fault: Fault, want: u32| matches!(fault.at, At::Index(n) if n == want);
        assert!(at_index(
            from_outcome(7, Outcome::FailAt(Code::RuntimeHeapLimit, 0)),
            7
        ));
        assert!(at_index(
            from_outcome(7, Outcome::FailAt(Code::RuntimeHeapLimit, 2)),
            9
        ));
        let wrong = from_outcome(7, Outcome::Fail(Code::RuntimeInternal));
        assert!(matches!(wrong.at, At::Zero));
        // a fault that was relative to the running instruction moves to the call
        assert!(at_index(at(7, Code::RuntimeStackOverflow.into()), 7));
    }
}
