//! The run of instructions that stay in their frame: moves, constants, steps,
//! jumps, scalars and the parts of a value that is already made. They touch
//! the registers of the frame and nothing below it, so the loop holds the
//! code, the registers and the pc, and gives any other instruction back.

use alloc::string::String;
use core::fmt::Write;

use micro_diag::Code;
use micro_format::{Instr, Op};
use micro_ports::Host;
use micro_value::{Scalar, Value};

use super::scalar::{compare, divide, float, floats, int, ints, overflow, quotient, remainder};
use super::{At, Fault, Flow, HEAP_MARGIN, INTERNAL, Turn, Vm, WRONG_TAG};

/// Why the loop ended.
pub(super) enum Left {
    /// The last instruction read needs the rest of the VM. The pc is past it.
    Rest,
    Call(Instr),
    Return(Instr),
    Flow(Flow),
}

/// The steps charged so far and the most that the run may charge.
pub(super) struct Meter {
    pub(super) steps: u64,
    pub(super) most: u64,
}

impl Meter {
    /// Charges `n` steps. Past the limit the run fails at span `s + k`, `k`
    /// being the steps that were left, and those `k` count as run (18.4.4).
    /// `room` is the free heap: a margin of it is for the allocation probes
    /// and the growth of the frames.
    #[inline]
    pub(super) fn step(&mut self, n: u32, turn: &mut Turn, room: usize) -> Result<Flow, Fault> {
        let steps = self.steps.saturating_add(u64::from(n));
        if steps > self.most {
            return Err(self.past_the_limit());
        }
        self.steps = steps;
        turn.used = turn.used.saturating_add(n);
        if room < HEAP_MARGIN {
            return Err(Code::RuntimeHeapLimit.into());
        }
        Ok(if turn.exhausted() {
            Flow::Yield
        } else {
            Flow::Next
        })
    }

    #[cold]
    fn past_the_limit(&mut self) -> Fault {
        let left = self.most.saturating_sub(self.steps);
        self.steps = self.steps.saturating_add(left);
        Fault {
            code: Code::RuntimeStepLimit,
            at: At::Offset(u32::try_from(left).unwrap_or(u32::MAX)),
        }
    }
}

#[inline(always)]
pub(super) fn get(registers: &[Value], r: u16) -> Result<&Value, Fault> {
    registers.get(usize::from(r)).ok_or(Fault::from(INTERNAL))
}

#[inline(always)]
fn slot(registers: &mut [Value], r: u16) -> Result<&mut Value, Fault> {
    registers
        .get_mut(usize::from(r))
        .ok_or(Fault::from(INTERNAL))
}

#[inline(always)]
fn put(registers: &mut [Value], r: u16, value: Scalar) -> Result<(), Fault> {
    slot(registers, r)?.put_scalar(value);
    Ok(())
}

/// The value when a copy of it is no clone; a profile counts every one.
#[inline(always)]
fn scalar(value: &Value) -> Option<Scalar> {
    if cfg!(feature = "profile") {
        return None;
    }
    value.scalar()
}

#[inline(always)]
fn copy(slot: &mut Value, value: &Value) {
    match scalar(value) {
        Some(scalar) => slot.put_scalar(scalar),
        None => *slot = value.clone(),
    }
}

/// Puts a copy of the value that `find` gives, which may be in a register.
#[inline(always)]
fn put_copy(
    registers: &mut [Value],
    r: u16,
    find: impl FnOnce(&[Value]) -> Result<&Value, Fault>,
) -> Result<(), Fault> {
    let value = find(registers)?;
    if let Some(scalar) = scalar(value) {
        return put(registers, r, scalar);
    }
    let value = value.clone();
    *slot(registers, r)? = value;
    Ok(())
}

#[inline(always)]
fn field(value: &Value, at: u16) -> Result<&Value, Fault> {
    let (_, fields) = value.as_struct().ok_or(WRONG_TAG)?;
    fields.get(usize::from(at)).ok_or(WRONG_TAG)
}

#[cold]
fn outside(note: &mut Option<super::Note>, index: i64, len: usize) -> Fault {
    let mut message = String::new();
    if message.try_reserve_exact(96).is_err() {
        return Code::RuntimeHeapLimit.into();
    }
    let _ = write!(message, "index {index} is outside a list of length {len}");
    *note = Some(message.into());
    Code::RuntimeIndexOutOfRange.into()
}

impl Vm<'_> {
    /// Runs the top frame up to an instruction that needs more than its
    /// registers, or that ends the turn. While a profile counts, it runs one.
    pub(super) fn local<H: Host>(&mut self, turn: &mut Turn, host: &H) -> Result<Left, Fault> {
        let one = self.profiling();
        let frame = self.state.frames.last_mut().ok_or(INTERNAL)?;
        let code = self
            .program
            .functions
            .get(frame.function)
            .ok_or(INTERNAL)?
            .code;
        let registers = self.state.registers.get_mut(frame.base..).ok_or(INTERNAL)?;
        let mut pc = frame.pc;
        let mut run = || loop {
            let i = Instr::read(code.get(pc).ok_or(INTERNAL)?);
            pc = pc.saturating_add(1);
            match i.op {
                Op::Move => {
                    put_copy(registers, i.a, |registers| get(registers, i.b))?;
                }
                Op::Const => {
                    let value = self.constants.get(i.index()).ok_or(INTERNAL)?;
                    copy(slot(registers, i.a)?, value);
                }
                Op::Step => match self.meter.step(u32::from(i.a), turn, host.available())? {
                    Flow::Next => {}
                    flow => return Ok(Left::Flow(flow)),
                },
                Op::Global => {
                    let value = self.globals.get(i.index()).ok_or(INTERNAL)?;
                    if value.is_void() {
                        return Err(INTERNAL.into());
                    }
                    copy(slot(registers, i.a)?, value);
                }
                Op::Jump => pc = i.index(),
                Op::JumpIfFalse => {
                    if !get(registers, i.a)?.as_bool().ok_or(WRONG_TAG)? {
                        pc = i.index();
                    }
                }
                Op::JumpIfTrue => {
                    if get(registers, i.a)?.as_bool().ok_or(WRONG_TAG)? {
                        pc = i.index();
                    }
                }
                Op::JumpVariant => {
                    // The variant of `R[a]` taken from `b` picks one of the `c`
                    // jumps after this instruction; one outside them skips
                    // the jumps.
                    let (ty, _) = get(registers, i.a)?.as_variant().ok_or(WRONG_TAG)?;
                    let pick = ty.index().wrapping_sub(u32::from(i.b));
                    pc = if pick < u32::from(i.c) {
                        let pick = usize::try_from(pick).map_err(|_| INTERNAL)?;
                        code.get(pc.saturating_add(pick))
                            .map(Instr::read)
                            .filter(|jump| jump.op == Op::Jump)
                            .ok_or(INTERNAL)?
                            .index()
                    } else {
                        pc.saturating_add(usize::from(i.c))
                    };
                }
                Op::Field => {
                    let chain = |pc: usize| {
                        let next = code.get(pc).map(Instr::read)?;
                        ((next.op, next.a, next.b) == (Op::Field, i.a, i.a)).then_some(next.c)
                    };
                    put_copy(registers, i.a, |registers| {
                        let mut value = field(get(registers, i.b)?, i.c)?;
                        // `a.b.c` is `field d,a,b; field d,d,c`: with `d`
                        // written again at once, `c` is read in place, with
                        // no copy of `b`.
                        if value.as_struct().is_some() && !one {
                            while let Some(c) = chain(pc) {
                                pc = pc.saturating_add(1);
                                value = field(value, c)?;
                            }
                        }
                        Ok(value)
                    })?;
                }
                Op::Payload => {
                    put_copy(registers, i.a, |registers| {
                        let (_, payload) = get(registers, i.b)?.as_variant().ok_or(WRONG_TAG)?;
                        payload.get(usize::from(i.c)).ok_or(WRONG_TAG)
                    })?;
                }
                Op::IsVariant => {
                    let (ty, _) = get(registers, i.b)?.as_variant().ok_or(WRONG_TAG)?;
                    let same = ty.index() == u32::from(i.c);
                    put(registers, i.a, Scalar::Bool(same))?;
                }
                Op::IsOk => {
                    let (ok, _) = get(registers, i.b)?.as_result().ok_or(WRONG_TAG)?;
                    put(registers, i.a, Scalar::Bool(ok))?;
                }
                Op::ResultValue => {
                    put_copy(registers, i.a, |registers| {
                        let (_, value) = get(registers, i.b)?.as_result().ok_or(WRONG_TAG)?;
                        Ok(value)
                    })?;
                }
                Op::ListLen => {
                    let list = get(registers, i.b)?.as_list().ok_or(WRONG_TAG)?;
                    let len = i64::try_from(list.len()).map_err(|_| INTERNAL)?;
                    put(registers, i.a, Scalar::Int(len))?;
                }
                Op::ListGet => {
                    let note = &mut self.note;
                    put_copy(registers, i.a, |registers| {
                        let list = get(registers, i.b)?.as_list().ok_or(WRONG_TAG)?;
                        let index = get(registers, i.c)?.as_int().ok_or(WRONG_TAG)?;
                        let item = usize::try_from(index).ok().and_then(|at| list.get(at));
                        item.ok_or_else(|| outside(note, index, list.len()))
                    })?;
                }
                Op::AddI => {
                    let (x, y) = ints(registers, i)?;
                    put(registers, i.a, Scalar::Int(overflow(x.checked_add(y))?))?;
                }
                Op::SubI => {
                    let (x, y) = ints(registers, i)?;
                    put(registers, i.a, Scalar::Int(overflow(x.checked_sub(y))?))?;
                }
                Op::MulI => {
                    let (x, y) = ints(registers, i)?;
                    put(registers, i.a, Scalar::Int(overflow(x.checked_mul(y))?))?;
                }
                Op::DivI => {
                    let (x, y) = ints(registers, i)?;
                    put(registers, i.a, Scalar::Int(divide(x, y)?))?;
                }
                Op::ModI => {
                    let (x, y) = ints(registers, i)?;
                    put(registers, i.a, Scalar::Int(remainder(x, y)?))?;
                }
                Op::NegI => {
                    let x = int(registers, i.b)?;
                    put(registers, i.a, Scalar::Int(overflow(x.checked_neg())?))?;
                }
                Op::LtI => {
                    let (x, y) = ints(registers, i)?;
                    put(registers, i.a, Scalar::Bool(x < y))?;
                }
                Op::LeI => {
                    let (x, y) = ints(registers, i)?;
                    put(registers, i.a, Scalar::Bool(x <= y))?;
                }
                Op::AddF => {
                    let (x, y) = floats(registers, i)?;
                    put(registers, i.a, Scalar::Float(x + y))?;
                }
                Op::SubF => {
                    let (x, y) = floats(registers, i)?;
                    put(registers, i.a, Scalar::Float(x - y))?;
                }
                Op::MulF => {
                    let (x, y) = floats(registers, i)?;
                    put(registers, i.a, Scalar::Float(x * y))?;
                }
                Op::DivF => {
                    let quotient = quotient(registers, i)?;
                    put(registers, i.a, Scalar::Float(quotient))?;
                }
                Op::NegF => {
                    let x = float(registers, i.b)?;
                    put(registers, i.a, Scalar::Float(-x))?;
                }
                Op::LtF => {
                    let (x, y) = floats(registers, i)?;
                    put(registers, i.a, Scalar::Bool(x < y))?;
                }
                Op::LeF => {
                    let (x, y) = floats(registers, i)?;
                    put(registers, i.a, Scalar::Bool(x <= y))?;
                }
                Op::Not => {
                    let x = get(registers, i.b)?.as_bool().ok_or(WRONG_TAG)?;
                    put(registers, i.a, Scalar::Bool(!x))?;
                }
                Op::Eq | Op::Ne | Op::Same => {
                    let (answer, units) = compare(registers, i)?;
                    put(registers, i.a, Scalar::Bool(answer))?;
                    if turn.ends_after(units) {
                        return Ok(Left::Flow(Flow::Yield));
                    }
                }
                Op::CallBuiltin => {
                    let Some(Some(entry)) = self.links.get(i.index()) else {
                        return Ok(Left::Rest);
                    };
                    let builtin = self.program.builtins.get(i.index()).ok_or(INTERNAL)?;
                    let first = usize::from(i.a);
                    let arity = usize::try_from(builtin.arity).map_err(|_| INTERNAL)?;
                    let window = registers.get_mut(first..first.saturating_add(arity));
                    let Some(units) = entry.call_in_place(window.ok_or(INTERNAL)?) else {
                        return Ok(Left::Rest);
                    };
                    if turn.ends_after(units) {
                        return Ok(Left::Flow(Flow::Yield));
                    }
                }
                Op::Call if !one => return Ok(Left::Call(i)),
                Op::Return if !one => return Ok(Left::Return(i)),
                _ => return Ok(Left::Rest),
            }
            if one {
                return Ok(Left::Flow(Flow::Next));
            }
        };
        let left = run();
        frame.pc = pc;
        left
    }
}
