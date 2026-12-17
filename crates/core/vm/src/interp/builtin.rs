use alloc::string::String;
use core::fmt::Write;

#[cfg(feature = "http")]
use micro_builtins::http::Http;
use micro_builtins::{Builtin, Env, Outcome, Res};
use micro_diag::Code;
use micro_ports::Host;
use micro_value::JsonNode;

use super::{At, Fault, Flow, INTERNAL, Turn, Vm, object::Sink};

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
        let builtin = self.program.builtins.get(index).ok_or(INTERNAL)?;
        let link = *self.links.get(index).ok_or(INTERNAL)?;
        let present = |entry: &Builtin| match entry {
            Builtin::Tcp(_) => self.net.present(),
            Builtin::Tls(_) => self.net.tls_present(),
            #[cfg(feature = "http")]
            Builtin::Http(op) => {
                if *op == Http::ConnectContext {
                    self.net.tls_present()
                } else if op.needs_net() {
                    self.net.present()
                } else {
                    true
                }
            }
            _ => true,
        };
        let Some(entry) = link.filter(present) else {
            if let Some(Some(function)) = self.host_links.get(index) {
                return self
                    .host_call(function, base.saturating_add(a), turn)
                    .map_err(Into::into);
            }
            let mut sink = Sink {
                text: String::new(),
                full: false,
            };
            write!(
                sink,
                "{}/{} is not in this VM's profile",
                builtin.key, builtin.arity
            )
            .map_err(|_| Code::RuntimeHeapLimit)?;
            self.note = Some(sink.text.into());
            return Err(Code::RuntimeUnsupportedBuiltin.into());
        };
        if entry == Builtin::Args {
            *self.register_mut(base, a)? = self.args.clone();
            return Ok(Flow::Next);
        }
        let arity = usize::try_from(builtin.arity).map_err(|_| INTERNAL)?;
        let start = base.saturating_add(a);
        let call = Call {
            base,
            a,
            start,
            arity,
        };
        let value = match entry {
            Builtin::Task(task) => return self.task_builtin(host, task, start, arity, turn),
            Builtin::Channel(channel) => return self.channel_builtin(host, channel, start, turn),
            Builtin::Tcp(op) => return self.tcp_builtin(host, op, start, arity, turn),
            Builtin::Tls(op) => return self.tls_builtin(host, op, start, arity, turn),
            #[cfg(feature = "http")]
            Builtin::Http(op) => return self.http_builtin(host, op, start, arity, turn),
            Builtin::EnumName | Builtin::EnumParse | Builtin::FailArg => {
                self.vm_builtin(entry, start, arity, turn)?
            }
            Builtin::Result(res) => return self.result_builtin(res, call),
            Builtin::JsonNode => {
                if let Some(JsonNode::Object(map)) = self.register(0, start)?.as_json() {
                    turn.charge(map.len());
                    for entry in map.walk() {
                        turn.charge(entry.key().byte_units());
                    }
                }
                self.json_node(start)?
            }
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
            .state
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

    fn builtin_error(
        &mut self,
        kind: &'static str,
        message: micro_value::Value,
        details: Option<micro_value::Value>,
        base: usize,
        a: usize,
    ) -> Result<(), Fault> {
        let value = if let Some(kit) = &self.error_kit {
            kit.builtin_failure_with_details(kind, message, details, &self.call_place()?)?
        } else {
            micro_value::Value::try_result(false, message).map_err(|_| Code::RuntimeHeapLimit)?
        };
        *self.register_mut(base, a)? = value;
        Ok(())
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
            .state
            .registers
            .get(start..start.saturating_add(arity))
            .ok_or(INTERNAL)?;
        let mut env = Env {
            program_name: &self.program_name,
            stdin: &mut self.stdin,
            cursor: &mut self.cursor,
        };
        let mut units = 0;
        let outcome = if matches!(entry, Builtin::Input(_)) {
            env.stdin.swap_reader(&mut self.state.stdin_seen);
            let outcome = entry.call_metered(args, host, &mut env, &mut units);
            env.stdin.swap_reader(&mut self.state.stdin_seen);
            outcome
        } else {
            entry.call_metered(args, host, &mut env, &mut units)
        };
        turn.charge(units);
        match outcome {
            Outcome::Done(value) => {
                *self.register_mut(base, a)? = value;
                Ok(Flow::Next)
            }
            Outcome::ErrorResult(kind, message) => {
                self.builtin_error(kind, message, None, base, a)?;
                Ok(Flow::Next)
            }
            Outcome::ErrorResultWithDetails(kind, message, details) => {
                self.builtin_error(kind, message, Some(details), base, a)?;
                Ok(Flow::Next)
            }
            Outcome::Optional(item) => {
                let value = self.optional(item)?;
                *self.register_mut(base, a)? = value;
                Ok(Flow::Next)
            }
            Outcome::Exit(code) => Ok(Flow::Exit(code)),
            Outcome::Wait => Ok(Flow::Wait),
            Outcome::Start(machine) => self.start_native(machine, start, turn, host),
            Outcome::FailAtWithText(code, n, message) => {
                self.note = Some(message.into());
                Err(Fault {
                    code,
                    at: At::Offset(n),
                })
            }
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
