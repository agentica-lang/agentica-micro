use alloc::vec::Vec;

use crate::limits::MAX_REGISTERS;
use crate::opcode::{Instr, Op};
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
    pub code: &'a [u8],
    pub instruction_spans: &'a [u8],
}

impl Function<'_> {
    pub fn instruction_count(&self) -> usize {
        self.code.len() / 8
    }

    /// The instruction at `pc`; `None` past the end or for an opcode that the
    /// table does not have.
    pub fn instruction(&self, pc: usize) -> Option<Instr> {
        let word = |n: usize| {
            let at = pc.checked_mul(8)?.checked_add(n.checked_mul(2)?)?;
            let bytes = self.code.get(at..at.checked_add(2)?)?;
            Some(u16::from_le_bytes([*bytes.first()?, *bytes.get(1)?]))
        };
        Some(Instr {
            op: Op::from_u16(word(0)?)?,
            a: word(1)?,
            b: word(2)?,
            c: word(3)?,
        })
    }

    /// The span index of the instruction at `pc`.
    pub fn span_of(&self, pc: usize) -> Option<u32> {
        let at = pc.checked_mul(4)?;
        let bytes = self.instruction_spans.get(at..at.checked_add(4)?)?;
        Some(u32::from_le_bytes([
            *bytes.first()?,
            *bytes.get(1)?,
            *bytes.get(2)?,
            *bytes.get(3)?,
        ]))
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
        let code = r.take(instructions.saturating_mul(8))?;
        r.charge(instructions.saturating_mul(cost::INSTRUCTION_SPAN))?;
        let instruction_spans = r.take(instructions.saturating_mul(4))?;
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
