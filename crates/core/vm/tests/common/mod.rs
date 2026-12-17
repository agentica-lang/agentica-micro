#![allow(clippy::disallowed_methods, clippy::disallowed_macros)]
//! A builder of whole `.agcb` files for the interpreter rows. Every file has
//! one source and at least 16 spans (as many as the longest function has
//! instructions); the span of an instruction is its index in its function, so
//! a fault names the instruction.
#![allow(dead_code, clippy::unwrap_used)]

use micro_format::version::{AGENTICA_VERSION, FORMAT_VERSION, MAGIC};
use micro_testkit::FakeHost;
use micro_vm::{Exit, Run, Status, TURN_STEPS, Vm};

pub const MOVE: u16 = 0;
pub const CONST: u16 = 1;
pub const STEP: u16 = 2;
pub const ADD_I: u16 = 3;
pub const SUB_I: u16 = 4;
pub const MUL_I: u16 = 5;
pub const DIV_I: u16 = 6;
pub const MOD_I: u16 = 7;
pub const NEG_I: u16 = 8;
pub const NOT: u16 = 9;
pub const LT_I: u16 = 10;
pub const LE_I: u16 = 11;
pub const EQ: u16 = 12;
pub const NE: u16 = 13;
pub const JUMP: u16 = 14;
pub const JUMP_IF_FALSE: u16 = 15;
pub const JUMP_IF_TRUE: u16 = 16;
pub const CALL: u16 = 17;
pub const RETURN: u16 = 19;
pub const ADD_F: u16 = 20;
pub const SUB_F: u16 = 21;
pub const MUL_F: u16 = 22;
pub const DIV_F: u16 = 23;
pub const NEG_F: u16 = 24;
pub const LT_F: u16 = 25;
pub const LE_F: u16 = 26;
pub const CALL_BUILTIN: u16 = 18;
pub const CONCAT: u16 = 27;
pub const TO_TEXT: u16 = 28;
pub const INSPECT: u16 = 29;
pub const LIST: u16 = 30;
pub const LIST_LEN: u16 = 31;
pub const LIST_GET: u16 = 32;
pub const SAME: u16 = 38;
pub const MAP: u16 = 43;
pub const MAP_GET: u16 = 44;
pub const RANGE: u16 = 47;
pub const RANGE_BOUNDS: u16 = 48;
pub const TAIL_CALL: u16 = 39;
pub const CALL_VALUE: u16 = 45;
pub const CLOSURE: u16 = 46;
pub const GLOBAL: u16 = 50;
pub const GLOBAL_SET: u16 = 51;
pub const STRUCT: u16 = 33;
pub const FIELD: u16 = 34;
pub const ENUM: u16 = 35;
pub const IS_VARIANT: u16 = 36;
pub const PAYLOAD: u16 = 37;
pub const STRUCT_WITH: u16 = 49;
pub const JUMP_VARIANT: u16 = 53;
pub const NO_MATCH: u16 = 54;
pub const ADD_U: u16 = 55;
pub const SUB_U: u16 = 56;
pub const MUL_U: u16 = 57;
pub const DIV_U: u16 = 58;
pub const MOD_U: u16 = 59;
pub const LT_U: u16 = 60;
pub const LE_U: u16 = 61;

pub enum K {
    Void,
    Nil,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(&'static str),
    Bytes(&'static [u8]),
    UInt64(u64),
}

pub struct F {
    pub params: u32,
    pub registers: u32,
    pub code: Vec<[u16; 4]>,
}

/// `op a b c`.
pub fn op(op: u16, a: u16, b: u16, c: u16) -> [u16; 4] {
    [op, a, b, c]
}

/// An instruction whose `b` and `c` are one 32-bit operand.
pub fn opx(op: u16, a: u16, bx: u32) -> [u16; 4] {
    [op, a, (bx & 0xffff) as u16, (bx >> 16) as u16]
}

fn u32s(n: usize) -> Vec<u8> {
    u32::try_from(n).unwrap().to_le_bytes().to_vec()
}

fn text(s: &str) -> Vec<u8> {
    [u32s(s.len()), s.as_bytes().to_vec()].concat()
}

/// What a run left: the outcome line, and the bytes of stdout and stderr. The
/// line is `ok VALUE steps=N`, `exit N steps=N` (`System.exit`) or `err CODE
/// span=S steps=N`.
pub struct Ran {
    pub line: String,
    pub stdout: String,
    pub stderr: String,
}

pub fn run_on(bytes: &[u8], limit: Option<u64>, name: &str, mut host: FakeHost) -> Ran {
    let mut vm = Vm::load(bytes).unwrap();
    vm.set_program_name(name).unwrap();
    if let Some(limit) = limit {
        vm.set_max_steps(limit);
    }
    let status = loop {
        match vm.run(&mut host, TURN_STEPS) {
            Status::Yielded => {}
            other => break other,
        }
    };
    let steps = vm.steps();
    let line = match status {
        Status::Finished(Exit::Code(code)) => match vm.result() {
            Some(value) => {
                let mut text = String::new();
                value.write_debug(&mut text).unwrap();
                format!("ok {text} steps={steps}")
            }
            None => format!("exit {code} steps={steps}"),
        },
        Status::Finished(Exit::Failed(d)) => {
            let span = d.span.map_or(-1, |s| i64::from(s.0));
            format!("err {} span={span} steps={steps}", d.code)
        }
        other => panic!("{other:?}"),
    };
    Ran {
        line,
        stdout: String::from_utf8(host.stdout().to_vec()).unwrap(),
        stderr: String::from_utf8(host.stderr().to_vec()).unwrap(),
    }
}

/// The outcome line of a run with no limit unless given.
pub fn run(bytes: &[u8], limit: Option<u64>) -> String {
    run_on(bytes, limit, "", FakeHost::new()).line
}

/// A file with the given constants, `globals` slots and functions; `entry` is
/// the index of the entry function.
pub fn file(constants: &[K], globals: usize, functions: &[F], entry: usize) -> Vec<u8> {
    file_with(&[], constants, globals, functions, entry)
}

/// As `file`, with the pairs of the Builtins section.
pub fn file_with(
    builtins: &[(&str, u32)],
    constants: &[K],
    globals: usize,
    functions: &[F],
    entry: usize,
) -> Vec<u8> {
    file_captures(builtins, constants, globals, functions, &[], entry)
}

/// As `file_with`, and `captures[i]` is the number of captures of function
/// `i` (0 past the end of the list).
pub fn file_captures(
    builtins: &[(&str, u32)],
    constants: &[K],
    globals: usize,
    functions: &[F],
    captures: &[u32],
    entry: usize,
) -> Vec<u8> {
    assemble(
        &Shapes::default(),
        builtins,
        constants,
        globals,
        functions,
        captures,
        entry,
    )
}

/// The structs (name and field names), the enums (name and variants with
/// their arities) and the updates (struct number and field numbers) of a file.
#[derive(Default)]
pub struct Shapes<'a> {
    pub structs: &'a [(&'a str, &'a [&'a str])],
    pub enums: &'a [(&'a str, &'a [(&'a str, u32)])],
    pub updates: &'a [(u32, &'a [u32])],
    pub builtins: &'a [(&'a str, u32)],
}

/// A file whose functions and constants are given, over `shapes`.
pub fn file_shapes(shapes: &Shapes, constants: &[K], functions: &[F]) -> Vec<u8> {
    assemble(shapes, shapes.builtins, constants, 0, functions, &[], 0)
}

fn assemble(
    shapes: &Shapes,
    builtins: &[(&str, u32)],
    constants: &[K],
    globals: usize,
    functions: &[F],
    captures: &[u32],
    entry: usize,
) -> Vec<u8> {
    let spans = functions
        .iter()
        .flat_map(|f| f.code.iter().enumerate())
        .map(|(pc, &[op, a, _, _])| pc.saturating_add(if op == STEP { usize::from(a) } else { 1 }))
        .fold(16, usize::max);
    let mut out = [
        MAGIC.to_vec(),
        FORMAT_VERSION.to_le_bytes().to_vec(),
        text(AGENTICA_VERSION),
        [u32s(1), text("m"), text("ab\n")].concat(),
        u32s(spans),
    ]
    .concat();
    for _ in 0..spans {
        out.extend([0, 1, 1, 1, 1].iter().flat_map(|n| u32s(*n)));
    }
    out.extend(u32s(constants.len()));
    for k in constants {
        match k {
            K::Void => out.push(0),
            K::Nil => out.push(1),
            K::Bool(b) => out.push(if *b { 3 } else { 2 }),
            K::Int(n) => out.extend([&[4][..], &n.to_le_bytes()].concat()),
            K::Float(x) => out.extend([&[5][..], &x.to_bits().to_le_bytes()].concat()),
            K::Str(s) => out.extend([&[6][..], &text(s)].concat()),
            K::Bytes(b) => out.extend([&[7][..], &u32s(b.len()), b].concat()),
            K::UInt64(n) => out.extend([&[8][..], &n.to_le_bytes()].concat()),
        }
    }
    out.extend(u32s(shapes.structs.len()));
    for (name, fields) in shapes.structs {
        out.extend([text(name), u32s(fields.len())].concat());
        out.extend(fields.iter().flat_map(|f| text(f)));
    }
    // types and decodable structs: empty
    out.extend(u32s(0).repeat(2));
    out.extend(u32s(shapes.enums.len()));
    for (name, variants) in shapes.enums {
        out.extend([text(name), u32s(variants.len())].concat());
        for (variant, arity) in *variants {
            out.extend([text(variant), u32s(*arity as usize)].concat());
        }
    }
    out.extend(u32s(shapes.updates.len()));
    for (target, fields) in shapes.updates {
        out.extend([u32s(*target as usize), u32s(fields.len())].concat());
        out.extend(fields.iter().flat_map(|f| u32s(*f as usize)));
    }
    out.extend(u32s(globals));
    out.extend(u32s(builtins.len()));
    for (key, arity) in builtins {
        out.extend([text(key), u32s(*arity as usize)].concat());
    }
    out.extend(u32s(functions.len()));
    for (i, f) in functions.iter().enumerate() {
        let name = format!("f{i}");
        let held = captures.get(i).copied().unwrap_or(0) as usize;
        out.extend([text(&name), u32s(f.params as usize), u32s(held)].concat());
        out.extend([u32s(f.registers as usize), u32s(0), u32s(0)].concat());
        out.extend(u32s(f.code.len()));
        out.extend(f.code.iter().flatten().flat_map(|w| w.to_le_bytes()));
        out.extend((0..f.code.len()).flat_map(u32s));
    }
    out.extend(u32s(entry));
    out
}
