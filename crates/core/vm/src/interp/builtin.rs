use alloc::string::String;

use micro_builtins::{Builtin, Env, Outcome, Res};
use micro_diag::Code;
use micro_ports::Host;

use super::{At, Fault, Flow, INTERNAL, Turn, Vm};

/// The window of a builtin call: where the result goes (`a` of the frame at
/// `base`) and the arguments, `arity` registers from `start`.
#[derive(Clone, Copy)]
struct Call {
    base: usize,
    a: usize,
    start: usize,
    arity: usize,
}

impl Vm<'_> {
    /// `CALL_BUILTIN a bx`: the window `R[a .. a+arity]` is the arguments and
    /// the result goes to `R[a]`. A pair that the link table does not have is
    /// refused here, at the call span (18.5.1).
    pub(super) fn call_builtin<H: Host>(
        &mut self,
        host: &mut H,
        base: usize,
        a: usize,
        index: usize,
        turn: &mut Turn,
    ) -> Result<Flow, Fault> {
        let entry =
            (*self.links.get(index).ok_or(INTERNAL)?).ok_or(Code::RuntimeUnsupportedBuiltin)?;
        if entry == Builtin::Args {
            *self.register_mut(base, a)? = self.args.clone();
            return Ok(Flow::Next);
        }
        let arity = usize::try_from(self.program.builtins.get(index).ok_or(INTERNAL)?.arity)
            .map_err(|_| INTERNAL)?;
        let start = base.saturating_add(a);
        let call = Call {
            base,
            a,
            start,
            arity,
        };
        let value = match entry {
            Builtin::EnumName | Builtin::EnumParse | Builtin::FailArg => {
                self.vm_builtin(entry, start, arity)?
            }
            Builtin::Result(res) => return self.result_builtin(res, call),
            _ => return self.other_builtin(host, entry, call, turn),
        };
        *self.register_mut(base, a)? = value;
        Ok(Flow::Next)
    }

    /// `ok`, `error` and the `Result.*` entries, which make an `Error` from
    /// the run's kit and the place of the call.
    fn result_builtin(&mut self, res: Res, call: Call) -> Result<Flow, Fault> {
        let Call {
            base,
            a,
            start,
            arity,
        } = call;
        let place = if res.needs_place() {
            self.call_place()?
        } else {
            String::new()
        };
        let args = self
            .registers
            .get(start..start.saturating_add(arity))
            .ok_or(INTERNAL)?;
        match res.call(args, self.error_kit.as_ref(), &place) {
            Outcome::Done(value) => {
                *self.register_mut(base, a)? = value;
                Ok(Flow::Next)
            }
            Outcome::FailAt(Code::RuntimeUnwrapError, 0) => Err(self.unwrap_failure(start)?),
            Outcome::Fail(code) => Err(Fault { code, at: At::Zero }),
            Outcome::FailAt(code, n) => Err(Fault {
                code,
                at: At::Offset(n),
            }),
            _ => Err(INTERNAL.into()),
        }
    }

    fn other_builtin<H: Host>(
        &mut self,
        host: &mut H,
        entry: Builtin,
        call: Call,
        turn: &mut Turn,
    ) -> Result<Flow, Fault> {
        let Call {
            base,
            a,
            start,
            arity,
        } = call;
        let args = self
            .registers
            .get(start..start.saturating_add(arity))
            .ok_or(INTERNAL)?;
        let mut env = Env {
            program_name: &self.program_name,
            stdin: &mut self.stdin,
        };
        match entry.call(args, host, &mut env) {
            Outcome::Done(value) => {
                *self.register_mut(base, a)? = value;
                Ok(Flow::Next)
            }
            Outcome::Optional(item) => {
                let value = self.optional(item)?;
                *self.register_mut(base, a)? = value;
                Ok(Flow::Next)
            }
            Outcome::Exit(code) => Ok(Flow::Exit(code)),
            Outcome::Wait => Ok(Flow::Wait),
            Outcome::Start(machine) => self.start_native(machine, start, turn),
            Outcome::FailAtWithMessage(code, n, message) => {
                self.note = Some(message.into());
                Err(Fault {
                    code,
                    at: At::Offset(n),
                })
            }
            Outcome::Fail(code) => Err(Fault { code, at: At::Zero }),
            Outcome::FailAt(code, n) => Err(Fault {
                code,
                at: At::Offset(n),
            }),
        }
    }
}
