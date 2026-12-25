macro_rules! opcodes {
    ($($name:ident),* $(,)?) => {
        /// The opcodes of §18.4.2, numbered in the order of the table.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Op {
            $($name,)*
        }

        impl Op {
            /// The opcode of a word of the file, if the table has it.
            #[inline(always)]
            pub fn from_u16(word: u16) -> Option<Op> {
                match word {
                    $(w if w == Op::$name as u16 => Some(Op::$name),)*
                    _ => None,
                }
            }
        }
    };
}

opcodes! {
    Move, Const, Step, AddI, SubI, MulI, DivI, ModI, NegI, Not, LtI, LeI, Eq, Ne,
    Jump, JumpIfFalse, JumpIfTrue, Call, CallBuiltin, Return, AddF, SubF, MulF,
    DivF, NegF, LtF, LeF, Concat, ToText, Inspect, List, ListLen, ListGet,
    Struct, Field, Enum, IsVariant, Payload, Same, TailCall, Try, IsOk,
    ResultValue, Map, MapGet, CallValue, Closure, Range, RangeBounds,
    StructWith, Global, GlobalSet, TryStep, JumpVariant, NoMatch, AddU, SubU,
    MulU, DivU, ModU, LtU, LeU,
}

/// An instruction: an opcode and its three operands. `bx` is `b` and `c` as
/// one 32-bit operand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Instr {
    pub op: Op,
    pub a: u16,
    pub b: u16,
    pub c: u16,
}

/// An instruction as the file stores it: `op a b c`, four little-endian `u16`.
pub type Word = [u8; 8];

impl Instr {
    /// The instruction of a word that the loader checked. An opcode that the
    /// table does not have reads as `TRY_STEP`, which no program has.
    #[inline(always)]
    #[allow(
        clippy::cast_possible_truncation,
        reason = "each operand is 16 of the 64 bits; one load, not one a byte"
    )]
    pub fn read(word: &Word) -> Self {
        let word = u64::from_le_bytes(*word);
        Self {
            op: Op::from_u16(word as u16).unwrap_or(Op::TryStep),
            a: (word >> 16) as u16,
            b: (word >> 32) as u16,
            c: (word >> 48) as u16,
        }
    }

    #[inline(always)]
    pub fn bx(&self) -> u32 {
        u32::from(self.b) | (u32::from(self.c) << 16)
    }

    /// `bx` as the index of a table; no table is as long as the end of `usize`.
    #[inline(always)]
    pub fn index(&self) -> usize {
        usize::try_from(self.bx()).unwrap_or(usize::MAX)
    }
}
