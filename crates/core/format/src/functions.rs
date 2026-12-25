use alloc::vec::Vec;

use crate::limits::MAX_REGISTERS;
use crate::opcode::{Instr, Op, Word};
use crate::reader::Reader;
use crate::{EntryFault, FunctionFault, IndexKind, LoadError, Table, cost};

/// A function as the file stores it. The instruction words (`op a b c`, four
/// little-endian `u16`) and the span index of each instruction (`u32`) stay as
/// the bytes of the file. `Program::parse` checks the opcodes, the operands and
/// the span indexes (`instructions::check_all`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Function<'a> {
    pub name: &'a str,
    pub params: u32,
    pub captures: u32,
    pub registers: u32,
    pub span: u32,
    pub prelude: bool,
    pub code: &'a [Word],
    pub instruction_spans: &'a [[u8; 4]],
}

impl Function<'_> {
    pub fn instruction_count(&self) -> usize {
        self.code.len()
    }

    /// The instruction at `pc`; `None` past the end or for an opcode that the
    /// table does not have.
    #[inline]
    pub fn instruction(&self, pc: usize) -> Option<Instr> {
        let word = self.code.get(pc)?;
        let [o0, o1, ..] = *word;
        Op::from_u16(u16::from_le_bytes([o0, o1]))?;
        Some(Instr::read(word))
    }

    /// The span index of the instruction at `pc`.
    pub fn span_of(&self, pc: usize) -> Option<u32> {
        Some(u32::from_le_bytes(*self.instruction_spans.get(pc)?))
    }
}

#[allow(
    clippy::disallowed_methods,
    reason = "the loader reserves the table before filling it"
)]
pub(crate) fn read<'a>(
    r: &mut Reader<'a>,
    span_count: usize,
) -> Result<Vec<Function<'a>>, LoadError> {
    let count = r.count(36, Table::Function)?;
    if count == 0 {
        return Err(LoadError::Function {
            what: FunctionFault::NoFunctions,
        });
    }
    let mut functions = r.table(count, cost::FUNCTION)?;
    for _ in 0..count {
        let name = r.str()?;
        let params = r.u32()?;
        let captures = r.u32()?;
        let registers = r.u32()?;
        let span = r.u32()?;
        let prelude = match r.u32()? {
            0 => false,
            1 => true,
            _ => {
                return Err(LoadError::Function {
                    what: FunctionFault::PreludeFlag,
                });
            }
        };
        let registers_fit = registers != 0
            && registers as usize <= MAX_REGISTERS
            && u64::from(params).saturating_add(u64::from(captures)) <= u64::from(registers);
        if !registers_fit {
            return Err(LoadError::Function {
                what: FunctionFault::Registers,
            });
        }
        if span as usize >= span_count {
            return Err(LoadError::IndexOutOfRange {
                what: IndexKind::Span,
            });
        }
        let instructions = r.count(12, Table::Instruction)?;
        if instructions == 0 {
            return Err(LoadError::Function {
                what: FunctionFault::Empty,
            });
        }
        r.charge(instructions.saturating_mul(cost::INSTRUCTION))?;
        let code = r.take(instructions.saturating_mul(8))?.as_chunks().0;
        r.charge(instructions.saturating_mul(cost::INSTRUCTION_SPAN))?;
        let instruction_spans = r.take(instructions.saturating_mul(4))?.as_chunks().0;
        functions.push(Function {
            name,
            params,
            captures,
            registers,
            span,
            prelude,
            code,
            instruction_spans,
        });
    }
    Ok(functions)
}

/// The index of `main` (or of `<start>`): in range, no parameters, no captures.
pub(crate) fn read_entry(r: &mut Reader<'_>, functions: &[Function<'_>]) -> Result<u32, LoadError> {
    let entry = r.u32()?;
    let function = functions
        .get(entry as usize)
        .ok_or(LoadError::IndexOutOfRange {
            what: IndexKind::Entry,
        })?;
    if function.params != 0 {
        return Err(LoadError::Entry {
            what: EntryFault::Parameters,
        });
    }
    if function.captures != 0 {
        return Err(LoadError::Entry {
            what: EntryFault::Captures,
        });
    }
    Ok(entry)
}
