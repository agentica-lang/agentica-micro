macro_rules! opcodes {
    ($($name:ident),* $(,)?) => {
        /// The opcodes of §18.4.2, numbered in the order of the table.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Op {
            $($name,)*
        }

        impl Op {
            const ALL: &'static [Op] = &[$(Op::$name,)*];

            /// The opcode of a word of the file, if the table has it.
            pub fn from_u16(word: u16) -> Option<Op> {
                Self::ALL.get(usize::from(word)).copied()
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

impl Instr {
    pub fn bx(&self) -> u32 {
        u32::from(self.b) | (u32::from(self.c) << 16)
    }
}
