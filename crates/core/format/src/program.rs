use alloc::vec::Vec;

use crate::enums::BuiltinEnum;
use crate::json::Records;
use crate::limits::MAX_GLOBALS;
use crate::reader::Reader;
use crate::{
    Builtin, Constant, Enum, Header, IndexKind, Limit, LoadError, Needs, Source, SpanRecord,
    Struct, Type, Update, Variant, builtins, constants, cost, enums, sources, spans, structs,
    types, updates,
};

/// A `.agcb` file read up to its builtins: every section of §18.3 from the
/// header to the Builtins section, each checked as its own rules say. Strings
/// and byte constants borrow from the bytes. The reader, with the memory
/// budget that is left, stays in the value for the sections that follow.
#[derive(Debug)]
pub struct Program<'a> {
    pub header: Header<'a>,
    pub sources: Vec<Source<'a>>,
    pub spans: Vec<SpanRecord>,
    pub constants: Vec<Constant<'a>>,
    pub structs: Vec<Struct<'a>>,
    pub types: Vec<Type>,
    pub enums: Vec<Enum<'a>>,
    pub variants: Vec<Variant<'a>>,
    pub updates: Vec<Update>,
    /// The number of Globals slots; the slots are not in the file.
    pub globals: u32,
    pub builtins: Vec<Builtin<'a>>,
    reader: Reader<'a>,
}

impl<'a> Program<'a> {
    /// Reads and checks the sections in file order, charging the memory budget
    /// of the load (4 times the file plus 1 MiB) before each table.
    pub fn parse(bytes: &'a [u8]) -> Result<Self, LoadError> {
        let mut r = Reader::new(bytes)?;
        let header = Header::read(&mut r)?;
        let (sources, lines) = sources::read(&mut r)?;
        let spans = spans::read(&mut r, &lines)?;
        let constants = constants::read(&mut r)?;
        let structs = structs::read(&mut r)?;
        let types = types::read(&mut r, structs.len())?;
        let records = Records::read_structs(&mut r, &structs, types.len())?;
        check_struct_types(&types, &records)?;
        let (enums, variants) = enums::read(&mut r)?;
        check_enum_types(&types, &enums, &variants)?;
        let updates = updates::read(&mut r, &structs)?;
        let globals = read_globals(&mut r)?;
        let builtins = builtins::read(&mut r)?;
        Ok(Self {
            header,
            sources,
            spans,
            constants,
            structs,
            types,
            enums,
            variants,
            updates,
            globals,
            builtins,
            reader: r,
        })
    }

    /// The bytes after the builtins: the sections not read yet.
    pub fn rest(&self) -> &'a [u8] {
        self.reader.rest()
    }
}

/// Only a slot count: the initializers are ordinary functions.
fn read_globals(r: &mut Reader<'_>) -> Result<u32, LoadError> {
    let globals = r.u32()?;
    let slots = globals as usize;
    if slots > MAX_GLOBALS {
        return Err(LoadError::TooMany {
            what: Limit::Globals,
        });
    }
    r.charge(slots.saturating_mul(cost::GLOBAL))?;
    Ok(globals)
}

/// A Struct type needs the record of its struct.
fn check_struct_types(types: &[Type], records: &Records) -> Result<(), LoadError> {
    let missing = types
        .iter()
        .any(|&ty| matches!(ty, Type::Struct(i) if !records.has_struct(i)));
    if missing {
        return Err(LoadError::TypeNeeds {
            what: Needs::StructRecord,
        });
    }
    Ok(())
}

/// An Enum type names an enum of the file; a JSON.Field or Optional type
/// needs the builtin enum of that name. The three builtin enums are found one
/// after the other, as the C loader does, so the first fault is the same.
fn check_enum_types(
    types: &[Type],
    enums: &[Enum<'_>],
    variants: &[Variant<'_>],
) -> Result<(), LoadError> {
    if types
        .iter()
        .any(|&ty| matches!(ty, Type::Enum(i) if i as usize >= enums.len()))
    {
        return Err(LoadError::IndexOutOfRange {
            what: IndexKind::Enum,
        });
    }
    let json_field = enums::find_builtin(BuiltinEnum::JsonField, enums, variants)?;
    if !json_field && types.iter().any(|ty| matches!(ty, Type::JsonField(_))) {
        return Err(LoadError::TypeNeeds {
            what: Needs::JsonFieldEnum,
        });
    }
    enums::find_builtin(BuiltinEnum::JsonNode, enums, variants)?;
    let optional = enums::find_builtin(BuiltinEnum::Optional, enums, variants)?;
    if !optional && types.iter().any(|ty| matches!(ty, Type::Optional(_))) {
        return Err(LoadError::TypeNeeds {
            what: Needs::OptionalEnum,
        });
    }
    Ok(())
}
