//! The operand rules of §18.4.2 and the rules of a whole function. They are
//! the ones that keep the VM from panicking or misbehaving: every register,
//! window and index is in range, jumps land in the function and loops pass a
//! `STEP`. The tags of the values are checked when the program runs.

use crate::opcode::{Instr, Op};
use crate::{Builtin, Function, InstructionFault, LoadError, Struct, Update, Variant};

/// The tables that the operands of an instruction refer to.
pub(crate) struct Context<'t, 'a> {
    pub(crate) spans: usize,
    pub(crate) constants: usize,
    pub(crate) globals: u32,
    pub(crate) structs: &'t [Struct<'a>],
    pub(crate) variants: &'t [Variant<'a>],
    pub(crate) updates: &'t [Update],
    pub(crate) builtins: &'t [Builtin<'a>],
    pub(crate) functions: &'t [Function<'a>],
    pub(crate) entry: u32,
}

fn fault(what: InstructionFault) -> LoadError {
    LoadError::Instruction { what }
}

fn ensure(ok: bool, what: InstructionFault) -> Result<(), LoadError> {
    ok.then_some(()).ok_or(fault(what))
}

/// Checks every function; `functions[i]` is function `i`.
pub(crate) fn check_all(ctx: &Context<'_, '_>) -> Result<(), LoadError> {
    let max_fields = ctx.structs.iter().map(|s| s.fields.len()).max();
    let max_arity = ctx.variants.iter().map(|v| v.arity as usize).max();
    for (index, f) in ctx.functions.iter().enumerate() {
        let checker = Checker {
            ctx,
            f,
            is_entry: index == ctx.entry as usize,
            max_fields: max_fields.unwrap_or(0),
            max_arity: max_arity.unwrap_or(0),
        };
        checker.function()?;
    }
    Ok(())
}

struct Checker<'c, 't, 'a> {
    ctx: &'c Context<'t, 'a>,
    f: &'c Function<'a>,
    is_entry: bool,
    max_fields: usize,
    max_arity: usize,
}

impl Checker<'_, '_, '_> {
    fn instruction(&self, pc: usize) -> Result<Instr, LoadError> {
        self.f
            .instruction(pc)
            .ok_or(fault(InstructionFault::Opcode))
    }

    fn function(&self) -> Result<(), LoadError> {
        let count = self.f.instruction_count();
        let last = self.instruction(count.saturating_sub(1))?;
        ensure(
            matches!(last.op, Op::Return | Op::Jump),
            InstructionFault::Structure,
        )?;
        let first = self.instruction(0)?;
        if first.op != Op::Step {
            let mut calls = false;
            for pc in 0..count {
                let op = self.instruction(pc)?.op;
                calls |= matches!(
                    op,
                    Op::Call | Op::TailCall | Op::CallBuiltin | Op::CallValue
                );
            }
            ensure(count <= 2 && !calls, InstructionFault::Structure)?;
        }
        let (mut sets_global, mut jumps_back) = (false, false);
        for pc in 0..count {
            let i = self.instruction(pc)?;
            let span = self.f.span_of(pc).unwrap_or(u32::MAX);
            self.spans(span, 1)?;
            self.instruction_rules(pc, i, span)?;
            match i.op {
                Op::GlobalSet => sets_global = true,
                Op::Jump | Op::JumpIfFalse | Op::JumpIfTrue => {
                    jumps_back |= i.bx() as usize <= pc;
                }
                _ => {}
            }
        }
        ensure(!(sets_global && jumps_back), InstructionFault::GlobalSet)
    }

    fn register(&self, x: u16) -> Result<(), LoadError> {
        ensure(u32::from(x) < self.f.registers, InstructionFault::Register)
    }

    /// `size` registers from `start`; `start` is checked even for a size of 0.
    fn window(&self, start: u16, size: usize) -> Result<(), LoadError> {
        self.register(start)?;
        let end = usize::from(start).saturating_add(size);
        ensure(end <= self.f.registers as usize, InstructionFault::Register)
    }

    fn spans(&self, first: u32, count: usize) -> Result<(), LoadError> {
        let end = (first as usize).saturating_add(count);
        ensure(end <= self.ctx.spans, InstructionFault::Span)
    }

    fn registers(&self, regs: &[u16]) -> Result<(), LoadError> {
        regs.iter().try_for_each(|&x| self.register(x))
    }

    fn index(&self, index: usize, len: usize) -> Result<(), LoadError> {
        ensure(index < len, InstructionFault::Index)
    }

    /// A direct call or a closure of the entry would run it again.
    fn not_entry(&self, target: u32) -> Result<(), LoadError> {
        let entry = self.ctx.globals != 0 && target == self.ctx.entry;
        ensure(!entry, InstructionFault::EntryCall)
    }

    fn jump(&self, pc: usize, target: u32) -> Result<(), LoadError> {
        let target = target as usize;
        ensure(target < self.f.instruction_count(), InstructionFault::Jump)?;
        if target <= pc {
            ensure(
                self.instruction(target)?.op == Op::Step,
                InstructionFault::Jump,
            )?;
        }
        Ok(())
    }

    fn instruction_rules(&self, pc: usize, i: Instr, span: u32) -> Result<(), LoadError> {
        let (a, b, c, bx) = (i.a, i.b, i.c, i.bx());
        let ctx = self.ctx;
        match i.op {
            Op::Move
            | Op::NegI
            | Op::NegF
            | Op::Not
            | Op::ToText
            | Op::Inspect
            | Op::ListLen
            | Op::Try
            | Op::IsOk
            | Op::ResultValue => self.registers(&[a, b]),
            Op::AddI
            | Op::SubI
            | Op::MulI
            | Op::DivI
            | Op::ModI
            | Op::LtI
            | Op::LeI
            | Op::Eq
            | Op::Ne
            | Op::AddF
            | Op::SubF
            | Op::MulF
            | Op::DivF
            | Op::LtF
            | Op::LeF
            | Op::AddU
            | Op::SubU
            | Op::MulU
            | Op::DivU
            | Op::ModU
            | Op::LtU
            | Op::LeU
            | Op::Concat
            | Op::ListGet
            | Op::MapGet
            | Op::Same => self.registers(&[a, b, c]),
            Op::Field => {
                self.registers(&[a, b])?;
                self.index(usize::from(c), self.max_fields)
            }
            Op::Payload => {
                self.registers(&[a, b])?;
                self.index(usize::from(c), self.max_arity)
            }
            Op::IsVariant => {
                self.registers(&[a, b])?;
                self.index(usize::from(c), ctx.variants.len())
            }
            Op::JumpVariant => {
                self.register(a)?;
                ensure(c != 0, InstructionFault::Operand)?;
                let end = usize::from(b).saturating_add(usize::from(c));
                ensure(end <= ctx.variants.len(), InstructionFault::Index)?;
                let first = pc.saturating_add(1);
                let table_end = first.saturating_add(usize::from(c));
                ensure(
                    table_end < self.f.instruction_count(),
                    InstructionFault::Jump,
                )?;
                (first..table_end).try_for_each(|at| {
                    ensure(self.instruction(at)?.op == Op::Jump, InstructionFault::Jump)
                })
            }
            Op::Struct => {
                self.register(a)?;
                let target = ctx.structs.get(usize::from(c));
                let target = target.ok_or(fault(InstructionFault::Index))?;
                self.window(b, target.fields.len())
            }
            Op::Enum => {
                self.register(a)?;
                let variant = ctx.variants.get(usize::from(c));
                let variant = variant.ok_or(fault(InstructionFault::Index))?;
                self.window(b, variant.arity as usize)
            }
            Op::StructWith => {
                self.register(a)?;
                let update = ctx.updates.get(usize::from(c));
                let update = update.ok_or(fault(InstructionFault::Index))?;
                self.window(b, update.fields.len().saturating_add(1))
            }
            Op::Const => {
                self.register(a)?;
                self.index(bx as usize, ctx.constants)
            }
            Op::Global => {
                self.register(a)?;
                self.index(bx as usize, ctx.globals as usize)
            }
            Op::GlobalSet => {
                self.register(a)?;
                self.index(bx as usize, ctx.globals as usize)?;
                ensure(self.is_entry, InstructionFault::GlobalSet)
            }
            Op::Step => {
                ensure(a >= 1, InstructionFault::Operand)?;
                self.spans(span, usize::from(a))
            }
            Op::List => {
                self.register(a)?;
                self.window(b, usize::from(c))
            }
            Op::Map => {
                self.register(a)?;
                ensure(c <= 255, InstructionFault::Operand)?;
                self.window(b, usize::from(c).saturating_mul(2))
            }
            Op::JumpIfFalse | Op::JumpIfTrue => {
                self.register(a)?;
                self.jump(pc, bx)
            }
            Op::Jump => self.jump(pc, bx),
            Op::Call | Op::TailCall => {
                let target = ctx.functions.get(bx as usize);
                let target = target.ok_or(fault(InstructionFault::Index))?;
                self.not_entry(bx)?;
                ensure(target.captures == 0, InstructionFault::Operand)?;
                self.window(a, target.params as usize)?;
                if i.op == Op::Call && target.prelude {
                    self.spans(span, (target.params as usize).saturating_add(1))?;
                }
                Ok(())
            }
            Op::CallBuiltin => {
                let builtin = ctx.builtins.get(bx as usize);
                let builtin = builtin.ok_or(fault(InstructionFault::Index))?;
                let prelude_only = builtin.key.starts_with("__");
                ensure(
                    !prelude_only || self.f.prelude,
                    InstructionFault::PreludeOnly,
                )?;
                self.window(a, builtin.arity as usize)?;
                self.spans(span, (builtin.arity as usize).saturating_add(1))
            }
            Op::CallValue => self.window(a, usize::from(b).saturating_add(1)),
            Op::Closure => {
                let target = ctx.functions.get(bx as usize);
                let target = target.ok_or(fault(InstructionFault::Index))?;
                self.not_entry(bx)?;
                self.window(a, target.captures as usize)
            }
            Op::Range => {
                self.register(a)?;
                self.window(b, 2)?;
                ensure(c <= 1, InstructionFault::Operand)
            }
            Op::RangeBounds => {
                self.window(a, 3)?;
                self.register(b)
            }
            Op::Return | Op::NoMatch => self.register(a),
            Op::TryStep => Err(LoadError::UnsupportedLazy),
        }
    }
}
