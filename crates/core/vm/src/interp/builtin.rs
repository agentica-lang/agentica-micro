use micro_builtins::{Builtin, Env, Outcome};
use micro_diag::Code;
use micro_ports::Host;

use super::{At, Fault, Flow, INTERNAL, Turn, Vm};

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
            Outcome::Fail(code) => Err(Fault { code, at: At::Zero }),
            Outcome::FailAt(code, n) => Err(Fault {
                code,
                at: At::Offset(n),
            }),
        }
    }
}
