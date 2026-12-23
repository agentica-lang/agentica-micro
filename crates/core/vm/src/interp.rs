use alloc::borrow::Cow;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::mem;

use micro_builtins::{Builtin, ErrorKit, Stdin};
use micro_diag::{Code, Diagnostic, Span};
use micro_format::{Constant, IndexKind, Instr, LoadError, Op, Program};
use micro_ports::Host;
use micro_value::{List, StructType, TextCursor, Value};

use crate::run::{Exit, Run, Status};

mod builtin;
mod channel;
mod enums;
mod function;
mod host;
#[cfg(feature = "http")]
mod http;
mod list;
mod map;
mod native;
mod net;
mod object;
mod place;
#[cfg(feature = "profile")]
mod profile;
mod range;
mod report;
mod resource;
mod result;
mod scalar;
mod task;
mod text;

/// Frames of a task (`AGC_DEFAULT_DEPTH`); one more is `RUNTIME-STACK-OVERFLOW`.
pub const MAX_FRAMES: usize = 10_000;
/// Registers of a task: 2^24 values.
pub const MAX_REGISTERS: usize = 1 << 24;
/// The steps of a turn (`AGC_TURN_STEPS`).
pub const TURN_STEPS: u32 = 2000;

/// Minimum free heap bytes required at each `STEP` as slack for the probes' own bookkeeping and frame growth.
pub const HEAP_MARGIN: usize = 4096;

#[derive(Debug, Clone, Copy)]
struct Frame {
    function: usize,
    pc: usize,
    base: usize,
    /// The absolute register that gets the result of `RETURN`.
    result: usize,
    /// The length of the register file before this frame's call: what a frame
    /// below may still use, and where `RETURN` cuts back to.
    floor: usize,
    /// A native builtin's frame (`List.map` and the like): it has no
    /// instructions, its state is the top of `natives`, and it does not count
    /// toward `MAX_FRAMES`.
    native: bool,
    /// The frame took the place of another by `TAIL_CALL`.
    tail: bool,
}

/// Where a fault is reported: the instruction's own span plus an offset, or
/// span 0 (a wrong tag, as in the C VM).
enum At {
    Offset(u32),
    Zero,
    /// A span of the file: the call that started a native frame.
    Index(u32),
    /// A span of the file that is already the place to report (`__fail_arg`
    /// chose the argument).
    Exact(u32),
}

struct Fault {
    code: Code,
    at: At,
}

impl From<Code> for Fault {
    fn from(code: Code) -> Self {
        Self {
            code,
            at: At::Offset(0),
        }
    }
}

/// An operand of the wrong kind: a file that no checker made.
const WRONG_TAG: Fault = Fault {
    code: Code::RuntimeInternal,
    at: At::Zero,
};

const INTERNAL: Code = Code::RuntimeInternal;

enum Flow {
    Next,
    Yield,
    YieldTurn,
    Done,
    /// `System.exit`: the whole run ends with this code.
    Exit(i64),
    /// A call has no input yet: the task waits, and the call runs again.
    Wait,
    Park,
    Sleep,
}

struct Turn {
    budget: u32,
    used: u32,
}

impl Turn {
    fn charge(&mut self, units: usize) {
        self.used = self
            .used
            .saturating_add(u32::try_from(units).unwrap_or(u32::MAX));
    }

    fn exhausted(&self) -> bool {
        self.used >= self.budget
    }
}

type MessageLimit<'a> = &'a dyn Fn(&[micro_ports::HostValue]) -> usize;

/// One task over a checked program. It borrows the file's bytes.
pub struct Vm<'a> {
    program: Program<'a>,
    constants: Vec<Value>,
    links: Vec<Option<Builtin>>,
    host_links: Vec<Option<&'a micro_ports::HostFunction<'a>>>,
    on_cancel: Option<&'a dyn Fn(micro_ports::HostCancel)>,
    max_message: Option<MessageLimit<'a>>,
    structs: Vec<Rc<StructType>>,
    variants: Vec<object::Variant>,
    /// What makes an `Error`, when the program has the record.
    error_kit: Option<ErrorKit>,
    /// The number of the first variant of the file's `Optional`.
    optional: Option<usize>,
    /// The words of a failure that carries the value in its message.
    note: Option<Cow<'static, str>>,
    program_name: String,
    json_diagnostics: bool,
    defer_task_summary: bool,
    task_summary: Option<String>,
    args: Value,
    stdin: Stdin,
    cursor: TextCursor,
    globals: Vec<Value>,
    state: task::State,
    scheduler: task::Scheduler,
    channels: channel::ChannelTable,
    resources: resource::Table,
    net: net::Network<'a>,
    steps: u64,
    max_steps: Option<u64>,
    exit: Option<Exit>,
    #[cfg(feature = "profile")]
    profile: Option<profile::Profile>,
}

fn reserve<T>(v: &mut Vec<T>, n: usize) -> Result<(), LoadError> {
    v.try_reserve_exact(n).map_err(|_| LoadError::TooMuchMemory)
}

impl<'a> Vm<'a> {
    /// The one way in for an adapter: bytes of an `.agcb`, never `format`.
    pub fn load(bytes: &'a [u8]) -> Result<Self, LoadError> {
        Self::load_with_registry(bytes, micro_ports::HostRegistry::new(&[]))
    }

    /// How many fields the named variant has in the first enum of this
    /// file with this name and variant count, or none when it has no
    /// such enum or variant. Whoever linked a host type of this shape
    /// gets the only enum of that name and count the load checks
    /// guarantee. It says nothing about the field types or the other
    /// variants, and the loader trusts the pinned compiler: this is
    /// no general ABI check. An adapter that lends a host type to a
    /// program can still tell a file compiled against an older shape
    /// of that type, by its arities, from one that fits it.
    pub fn variant_arity(&self, owner: &str, variants: usize, variant: &str) -> Option<usize> {
        let owner = host::enums(&self.program, owner, variants).next()?;
        self.program
            .variants
            .iter()
            .find(|v| v.name == variant && usize::try_from(v.owner) == Ok(owner))
            .and_then(|v| usize::try_from(v.arity).ok())
    }

    /// Whether a linked host function has a key with this prefix.
    pub fn uses_host(&self, prefix: &str) -> bool {
        self.host_links
            .iter()
            .flatten()
            .any(|f| f.key.starts_with(prefix))
    }

    #[allow(
        clippy::disallowed_methods,
        reason = "load tables and the entry frame reserve their slots before filling"
    )]
    pub fn load_with_registry(
        bytes: &'a [u8],
        registry: micro_ports::HostRegistry<'a>,
    ) -> Result<Self, LoadError> {
        host::validate(&registry)?;
        let program = Program::parse(bytes)?;
        let mut constants = Vec::new();
        reserve(&mut constants, program.constants.len())?;
        for constant in &program.constants {
            constants.push(match constant {
                Constant::Void => Value::void(),
                Constant::Nil => Value::nil(),
                Constant::Bool(b) => Value::bool(*b),
                Constant::Int(n) => Value::int(*n),
                Constant::Float(x) => Value::float(*x),
                Constant::String(s) => {
                    Value::try_string(s).map_err(|_| LoadError::TooMuchMemory)?
                }
                Constant::Bytes(b) => Value::try_bytes(b).map_err(|_| LoadError::TooMuchMemory)?,
                Constant::UInt64(n) => Value::uint64(*n),
            });
        }
        let mut links = Vec::new();
        let mut host_links = Vec::new();
        reserve(&mut links, program.builtins.len())?;
        for (index, b) in program.builtins.iter().enumerate() {
            let link = micro_builtins::link(b.key, b.arity);
            links.push(link);
            if link.is_some() || micro_builtins::outside_profile(b.key, b.arity) {
                continue;
            }
            if let Some(function) = registry
                .functions()
                .iter()
                .find(|f| f.key == b.key && u32::try_from(f.params.len()) == Ok(b.arity))
            {
                host::check_types(&program, function)?;
                if host_links.is_empty() {
                    reserve(&mut host_links, program.builtins.len())?;
                }
                host_links.resize(index, None);
                host_links.push(Some(function));
            } else {
                return Err(LoadError::UnknownBuiltin {
                    key: host::copy_key(b.key)?,
                    arity: b.arity,
                });
            }
        }
        let (structs, variants) = object::tables(&program)?;
        let error_kit = object::error_kit(&program, &structs, &variants)?;
        let optional = program
            .optional
            .and_then(|n| program.enums.get(n))
            .and_then(|e| usize::try_from(e.first_variant).ok());
        let slots = usize::try_from(program.globals).map_err(|_| LoadError::TooMuchMemory)?;
        let mut globals = Vec::new();
        reserve(&mut globals, slots)?;
        globals.resize(slots, Value::void());
        let entry = usize::try_from(program.entry).map_err(|_| LoadError::TooMuchMemory)?;
        let entry_function = program
            .functions
            .get(entry)
            .ok_or(LoadError::IndexOutOfRange {
                what: IndexKind::Entry,
            })?;
        let registers =
            usize::try_from(entry_function.registers).map_err(|_| LoadError::TooMuchMemory)?;
        let mut file = Vec::new();
        reserve(&mut file, registers)?;
        file.resize(registers, Value::nil());
        let mut frames = Vec::new();
        reserve(&mut frames, 1)?;
        frames.push(Frame {
            function: entry,
            pc: 0,
            base: 0,
            result: 0,
            floor: 0,
            native: false,
            tail: false,
        });
        let stdin = Stdin::default();
        let stdin_seen = stdin.terminal_count();
        Ok(Self {
            program,
            constants,
            links,
            host_links,
            on_cancel: registry.cancel_hook(),
            max_message: registry.message_hook(),
            structs,
            variants,
            error_kit,
            optional,
            note: None,
            json_diagnostics: false,
            defer_task_summary: false,
            task_summary: None,
            program_name: String::new(),
            args: Value::try_list(
                List::try_build(0, core::iter::empty()).map_err(|_| LoadError::TooMuchMemory)?,
            )
            .map_err(|_| LoadError::TooMuchMemory)?,
            stdin,
            cursor: TextCursor::default(),
            globals,
            state: task::State {
                registers: file,
                frames,
                stdin_seen,
                ..task::State::default()
            },
            scheduler: task::Scheduler::new()?,
            channels: channel::ChannelTable::new()?,
            resources: resource::Table::new()?,
            net: net::Network::default(),
            steps: 0,
            max_steps: None,
            exit: None,
            #[cfg(feature = "profile")]
            profile: None,
        })
    }

    /// The most steps the run may charge (`--max-steps`).
    pub fn set_max_steps(&mut self, limit: u64) {
        self.max_steps = Some(limit);
    }

    /// What `System.program_name` gives.
    pub fn set_program_name(&mut self, name: &str) -> Result<(), Diagnostic> {
        self.program_name
            .try_reserve_exact(name.len().saturating_sub(self.program_name.len()))
            .map_err(|_| Diagnostic::new(Code::RuntimeHeapLimit))?;
        self.program_name.clear();
        self.program_name.push_str(name);
        Ok(())
    }

    /// What `System.args` gives: the program's arguments, in order.
    #[allow(
        clippy::disallowed_methods,
        reason = "one slot is reserved per argument"
    )]
    pub fn set_args<S: AsRef<str>>(&mut self, args: &[S]) -> Result<(), Diagnostic> {
        let heap = || Diagnostic::new(Code::RuntimeHeapLimit);
        let mut values = Vec::new();
        values.try_reserve_exact(args.len()).map_err(|_| heap())?;
        for arg in args {
            values.push(Value::try_string(arg.as_ref()).map_err(|_| heap())?);
        }
        let items = List::try_build(values.len(), values.into_iter()).map_err(|_| heap())?;
        self.args = Value::try_list(items).map_err(|_| heap())?;
        Ok(())
    }

    /// The steps charged so far.
    pub fn steps(&self) -> u64 {
        self.steps
    }

    /// What `main` returned, once the run has finished without a failure.
    pub fn result(&self) -> Option<&Value> {
        self.state.result.as_ref()
    }

    fn register(&self, base: usize, r: usize) -> Result<&Value, Fault> {
        self.state
            .registers
            .get(base.saturating_add(r))
            .ok_or(INTERNAL.into())
    }

    fn register_mut(&mut self, base: usize, r: usize) -> Result<&mut Value, Fault> {
        self.state
            .registers
            .get_mut(base.saturating_add(r))
            .ok_or(INTERNAL.into())
    }

    fn top(&self) -> Result<Frame, Fault> {
        self.state.frames.last().copied().ok_or(INTERNAL.into())
    }

    /// Makes the register file `len` long, new registers nil.
    fn grow(&mut self, len: usize) -> Result<(), Fault> {
        if len > MAX_REGISTERS {
            return Err(Code::RuntimeStackOverflow.into());
        }
        if let Some(more) = len.checked_sub(self.state.registers.len()) {
            self.state
                .registers
                .try_reserve(more)
                .map_err(|_| Code::RuntimeHeapLimit)?;
            self.state.registers.resize_with(len, Value::nil);
        }
        Ok(())
    }

    fn turn<H: Host>(&mut self, host: &mut H, turn: &mut Turn) -> Result<Flow, Diagnostic> {
        #[cfg(feature = "profile")]
        self.count_turn_start();
        loop {
            let (instr, span) = self.fetch().map_err(|f| Diagnostic::new(f.code))?;
            self.state.span = span;
            #[cfg(feature = "profile")]
            let before = self.before(instr, host);
            let outcome = self.exec(instr, turn, host);
            #[cfg(feature = "profile")]
            self.count(before, &outcome, host);
            match outcome {
                Ok(Flow::Next) if turn.used != 0 && turn.exhausted() => return Ok(Flow::Yield),
                Ok(Flow::Next) => {}
                Ok(flow @ (Flow::Wait | Flow::Park)) => {
                    let frame = self
                        .state
                        .frames
                        .last_mut()
                        .ok_or(Diagnostic::new(INTERNAL))?;
                    frame.pc = frame.pc.saturating_sub(1);
                    return Ok(flow);
                }
                Ok(flow) => return Ok(flow),
                Err(f) => {
                    let span = match f.at {
                        At::Zero => self.reported(0, -1),
                        At::Offset(n) => self.reported(span.saturating_add(n), -1),
                        At::Index(n) => self.reported(n, -1),
                        At::Exact(n) => n,
                    };
                    return Err(Diagnostic::new(f.code).at(Span(span)));
                }
            }
        }
    }

    /// The next instruction and its span index; the pc moves past it.
    fn fetch(&mut self) -> Result<(Instr, u32), Fault> {
        let frame = self.state.frames.last_mut().ok_or(INTERNAL)?;
        let function = self.program.functions.get(frame.function).ok_or(INTERNAL)?;
        let instr = function.instruction(frame.pc).ok_or(INTERNAL)?;
        let span = function.span_of(frame.pc).ok_or(INTERNAL)?;
        frame.pc = frame.pc.saturating_add(1);
        Ok((instr, span))
    }

    fn exec<H: Host>(&mut self, i: Instr, turn: &mut Turn, host: &mut H) -> Result<Flow, Fault> {
        let base = self.top()?.base;
        let (a, b) = (usize::from(i.a), usize::from(i.b));
        let bx = usize::try_from(i.bx()).map_err(|_| INTERNAL)?;
        match i.op {
            Op::Move => {
                let value = self.register(base, b)?.clone();
                *self.register_mut(base, a)? = value;
            }
            Op::Const => {
                let value = self.constants.get(bx).cloned().ok_or(INTERNAL)?;
                *self.register_mut(base, a)? = value;
            }
            Op::Step => return self.step(u32::from(i.a), turn, host),
            Op::Call => self.call(base, a, bx)?,
            Op::CallValue => self.call_value(base, a, b)?,
            Op::Closure => self.closure(base, a, bx)?,
            Op::TailCall => self.tail_call(base, a, bx)?,
            Op::Return => return self.ret(base, a, turn, host),
            Op::Global => {
                let value = self.globals.get(bx).ok_or(INTERNAL)?;
                if value.is_void() {
                    return Err(INTERNAL.into());
                }
                let value = value.clone();
                *self.register_mut(base, a)? = value;
            }
            Op::GlobalSet => {
                let value = self.register(base, a)?.clone();
                *self.globals.get_mut(bx).ok_or(INTERNAL)? = value;
            }
            Op::Jump => self.jump(bx)?,
            Op::JumpIfFalse => {
                if !self.register(base, a)?.as_bool().ok_or(WRONG_TAG)? {
                    self.jump(bx)?;
                }
            }
            Op::JumpIfTrue => {
                if self.register(base, a)?.as_bool().ok_or(WRONG_TAG)? {
                    self.jump(bx)?;
                }
            }
            Op::CallBuiltin => return self.call_builtin(host, base, a, bx, turn),
            Op::Concat | Op::ToText | Op::Inspect => turn.charge(self.text(i, base)?),
            Op::List | Op::ListLen | Op::ListGet => self.list(i, base)?,
            Op::Map | Op::MapGet => turn.charge(self.map(i, base)?),
            Op::Range | Op::RangeBounds => self.range(i, base)?,
            Op::Try | Op::IsOk | Op::ResultValue => return self.result_op(i, base, turn, host),
            Op::Struct
            | Op::Field
            | Op::Enum
            | Op::IsVariant
            | Op::Payload
            | Op::JumpVariant
            | Op::NoMatch => self.object(i, base)?,
            Op::StructWith => {
                let (_, fields) = self.register(base, b)?.as_struct().ok_or(WRONG_TAG)?;
                turn.charge(fields.len() / 4);
                self.object(i, base)?;
            }
            Op::Eq | Op::Ne | Op::Same => {
                let left = self.register(base, b)?;
                let right = self.register(base, usize::from(i.c))?;
                turn.charge(left.equality_units(right));
                return self.scalar(i, base);
            }
            _ => return self.scalar(i, base),
        }
        Ok(Flow::Next)
    }

    fn jump(&mut self, target: usize) -> Result<(), Fault> {
        self.state.frames.last_mut().ok_or(INTERNAL)?.pc = target;
        Ok(())
    }

    /// Charges `n` steps. Past the limit the run fails at span `s + k`, `k`
    /// being the steps that were left, and those `k` count as run (18.4.4).
    /// Also checks the heap margin for slack in allocation probes and frame growth.
    fn step<H: Host>(&mut self, n: u32, turn: &mut Turn, host: &mut H) -> Result<Flow, Fault> {
        let left = self
            .max_steps
            .map_or(u64::MAX, |max| max.saturating_sub(self.steps));
        if left < u64::from(n) {
            self.steps = self.steps.saturating_add(left);
            return Err(Fault {
                code: Code::RuntimeStepLimit,
                at: At::Offset(u32::try_from(left).unwrap_or(u32::MAX)),
            });
        }
        self.steps = self.steps.saturating_add(u64::from(n));
        turn.used = turn.used.saturating_add(n);
        if host.available() < HEAP_MARGIN {
            return Err(Code::RuntimeHeapLimit.into());
        }
        Ok(if turn.exhausted() {
            Flow::Yield
        } else {
            Flow::Next
        })
    }

    #[allow(
        clippy::disallowed_methods,
        reason = "a frame slot is reserved before pushing"
    )]
    fn call(&mut self, base: usize, a: usize, function: usize) -> Result<(), Fault> {
        let callee = *self.program.functions.get(function).ok_or(INTERNAL)?;
        if self.depth() >= MAX_FRAMES {
            return Err(Code::RuntimeStackOverflow.into());
        }
        let new_base = base.saturating_add(a);
        let registers = usize::try_from(callee.registers).map_err(|_| INTERNAL)?;
        let floor = self.state.registers.len();
        self.grow(new_base.saturating_add(registers))?;
        self.state
            .frames
            .try_reserve(1)
            .map_err(|_| Code::RuntimeHeapLimit)?;
        self.state.frames.push(Frame {
            function,
            pc: 0,
            base: new_base,
            result: new_base,
            floor,
            native: false,
            tail: false,
        });
        Ok(())
    }

    /// The frame is replaced: the parameters move down to `R[0..]`, and the
    /// registers above them that no frame below needs are freed.
    fn tail_call(&mut self, base: usize, a: usize, function: usize) -> Result<(), Fault> {
        let callee = *self.program.functions.get(function).ok_or(INTERNAL)?;
        let params = usize::try_from(callee.params).map_err(|_| INTERNAL)?;
        let registers = usize::try_from(callee.registers).map_err(|_| INTERNAL)?;
        for n in 0..params {
            // Moved out, so the old slot is nil: unlike the C VM, which copies.
            // Not visible in compiler output.
            let value = mem::replace(self.register_mut(base, a.saturating_add(n))?, Value::nil());
            *self.register_mut(base, n)? = value;
        }
        let (floor, old) = {
            let frame = self.top()?;
            (frame.floor, self.registers_of(frame.function)?)
        };
        self.clear(
            base.saturating_add(params),
            base.saturating_add(old).min(floor),
        );
        self.state
            .registers
            .truncate(floor.max(base.saturating_add(params)));
        self.grow(base.saturating_add(registers))?;
        let frame = self.state.frames.last_mut().ok_or(INTERNAL)?;
        frame.function = function;
        frame.pc = 0;
        frame.tail = true;
        Ok(())
    }

    fn registers_of(&self, function: usize) -> Result<usize, Fault> {
        let callee = self.program.functions.get(function).ok_or(INTERNAL)?;
        Ok(usize::try_from(callee.registers).map_err(|_| INTERNAL)?)
    }

    /// Sets the registers `[from, to)` to nil: a frame that ends inside the
    /// caller's window must not keep its values (and resources) alive there.
    fn clear(&mut self, from: usize, to: usize) {
        if let Some(slots) = self.state.registers.get_mut(from..to) {
            slots.fill_with(Value::nil);
        }
    }

    fn ret<H: Host>(
        &mut self,
        base: usize,
        a: usize,
        turn: &mut Turn,
        host: &mut H,
    ) -> Result<Flow, Fault> {
        // Moved out, so R[a] is nil afterwards: unlike the C VM, which copies.
        // Not visible in compiler output.
        let value = mem::replace(self.register_mut(base, a)?, Value::nil());
        let done = self.state.frames.pop().ok_or(INTERNAL)?;
        if self.state.frames.is_empty() {
            self.state.result = Some(value);
            return Ok(Flow::Done);
        }
        let registers = self.registers_of(done.function)?;
        self.clear(
            done.base,
            done.base.saturating_add(registers).min(done.floor),
        );
        *self.state.registers.get_mut(done.result).ok_or(INTERNAL)? = value;
        self.state.registers.truncate(done.floor);
        if self.state.frames.last().is_some_and(|f| f.native) {
            return self.resume_native(turn, true, host);
        }
        Ok(Flow::Next)
    }
}

impl<H: Host> Run<H> for Vm<'_> {
    fn run(&mut self, host: &mut H, budget: u32) -> Status {
        if let Some(exit) = self.exit {
            return Status::Finished(exit);
        }
        let exit = match self.run_scheduled(host, budget) {
            Ok(Status::Finished(exit)) => exit,
            Ok(status) => return status,
            Err(diagnostic) => Exit::Failed(diagnostic),
        };
        self.stop_tasks();
        self.exit = Some(exit);
        Status::Finished(exit)
    }
}
