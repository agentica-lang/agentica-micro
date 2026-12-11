use alloc::vec::Vec;

use crate::enums::BuiltinEnum;
use crate::json::{Records, Tables};
use crate::limits::MAX_GLOBALS;
use crate::reader::Reader;
use crate::{
    Builtin, Constant, Enum, Function, Header, IndexKind, Limit, LoadError, Needs, Source,
    SpanRecord, Struct, Type, Update, Variant, builtins, constants, cost, enums, functions,
    instructions, sources, spans, structs, types, updates,
};

/// A checked `.agcb` file: every section of §18.3, each as its own rules say.
/// Strings, byte constants and instruction words borrow from the bytes. The
/// typed JSON records are checked and then dropped.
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
    /// The number of the builtin enum `Optional`, when the file has one.
    pub optional: Option<usize>,
    pub json_node: Option<usize>,
    /// The number of the builtin record `Error`, when the file has one: a
    /// struct of that name with the six fields and field types of the record
    /// (`agc_error_struct`).
    pub error: Option<usize>,
    pub updates: Vec<Update>,
    /// The number of Globals slots; the slots are not in the file.
    pub globals: u32,
    pub builtins: Vec<Builtin<'a>>,
    pub functions: Vec<Function<'a>>,
    pub entry: u32,
}

impl<'a> Program<'a> {
    /// Reads and checks the whole file in order, charging the memory budget of
    /// the load (4 times the file plus 1 MiB) before each table, then checks
    /// every instruction and function.
    pub fn parse(bytes: &'a [u8]) -> Result<Self, LoadError> {
        let mut r = Reader::new(bytes)?;
        let header = Header::read(&mut r)?;
        let (sources, lines) = sources::read(&mut r)?;
        let spans = spans::read(&mut r, &lines)?;
        let constants = constants::read(&mut r)?;
        let structs = structs::read(&mut r)?;
        let types = types::read(&mut r, structs.len())?;
        let mut records = Records::read_structs(&mut r, &structs, types.len())?;
        check_struct_types(&types, &records)?;
        let (enums, variants) = enums::read(&mut r)?;
        let (optional, json_node) = check_enum_types(&types, &enums, &variants)?;
        let error = error_record(&structs, &types, &records, optional.is_some());
        let updates = updates::read(&mut r, &structs)?;
        let globals = read_globals(&mut r)?;
        let builtins = builtins::read(&mut r)?;
        let functions = functions::read(&mut r, spans.len())?;
        let entry = functions::read_entry(&mut r, &functions)?;
        let tables = Tables {
            structs: &structs,
            types: &types,
            enums: &enums,
            variants: &variants,
            constants: &constants,
        };
        records.read_optional(&mut r, &tables)?;
        if r.left() != 0 {
            return Err(LoadError::TrailingBytes);
        }
        check_records_of_types(&types, &records)?;
        instructions::check_all(&instructions::Context {
            spans: spans.len(),
            constants: constants.len(),
            globals,
            structs: &structs,
            variants: &variants,
            updates: &updates,
            builtins: &builtins,
            functions: &functions,
            entry,
        })?;
        Ok(Self {
            header,
            sources,
            spans,
            constants,
            structs,
            types,
            enums,
            variants,
            optional,
            json_node,
            error,
            updates,
            globals,
            builtins,
            functions,
            entry,
        })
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
fn check_struct_types(types: &[Type], records: &Records<'_>) -> Result<(), LoadError> {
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

/// The fields of the builtin `Error`, in order, and the type of each: String,
/// String, `Optional[Int]`, `Map[String, String]`, `Optional[Error]` and String.
const ERROR_FIELDS: [&str; 6] = ["kind", "message", "code", "details", "cause", "location"];

/// The struct that is the builtin `Error`: the first of that name and fields,
/// when the file has the enum `Optional` (code and cause are Optionals) and
/// its field types are the record's. A file from before the name was reserved
/// may have a struct of its own with them otherwise, which is not the record.
fn error_record(
    structs: &[Struct<'_>],
    types: &[Type],
    records: &Records<'_>,
    has_optional: bool,
) -> Option<usize> {
    if !has_optional {
        return None;
    }
    let found = structs
        .iter()
        .position(|s| s.name == "Error" && s.fields == ERROR_FIELDS)?;
    let t = records.field_types(u32::try_from(found).ok()?)?;
    let at = |k: usize| types.get(usize::try_from(*t.get(k)?).ok()?).copied();
    let inner = |ty: Option<Type>| match ty? {
        Type::Optional(i) | Type::Map(i) => types.get(usize::try_from(i).ok()?).copied(),
        _ => None,
    };
    let me = u32::try_from(found).ok()?;
    let typed = at(0) == Some(Type::String)
        && at(1) == Some(Type::String)
        && matches!(at(2), Some(Type::Optional(_)))
        && inner(at(2)) == Some(Type::Int)
        && matches!(at(3), Some(Type::Map(_)))
        && inner(at(3)) == Some(Type::String)
        && matches!(at(4), Some(Type::Optional(_)))
        && inner(at(4)) == Some(Type::Struct(me))
        && at(5) == Some(Type::String);
    typed.then_some(found)
}

/// An Enum type names an enum of the file; a JSON.Field or Optional type
/// needs the builtin enum of that name. The three builtin enums are found one
/// after the other, as the C loader does, so the first fault is the same.
fn check_enum_types(
    types: &[Type],
    enums: &[Enum<'_>],
    variants: &[Variant<'_>],
) -> Result<(Option<usize>, Option<usize>), LoadError> {
    if types
        .iter()
        .any(|&ty| matches!(ty, Type::Enum(i) if i as usize >= enums.len()))
    {
        return Err(LoadError::IndexOutOfRange {
            what: IndexKind::Enum,
        });
    }
    let json_field = enums::find_builtin(BuiltinEnum::JsonField, enums, variants)?;
    if json_field.is_none() && types.iter().any(|ty| matches!(ty, Type::JsonField(_))) {
        return Err(LoadError::TypeNeeds {
            what: Needs::JsonFieldEnum,
        });
    }
    let json_node = enums::find_builtin(BuiltinEnum::JsonNode, enums, variants)?;
    let optional = enums::find_builtin(BuiltinEnum::Optional, enums, variants)?;
    if optional.is_none() && types.iter().any(|ty| matches!(ty, Type::Optional(_))) {
        return Err(LoadError::TypeNeeds {
            what: Needs::OptionalEnum,
        });
    }
    Ok((optional, json_node))
}

/// What a type needs from the optional sections, checked after them: an Enum
/// type needs the payload types of its enum, an Instance type an instance.
fn check_records_of_types(types: &[Type], records: &Records<'_>) -> Result<(), LoadError> {
    for ty in types {
        match *ty {
            Type::Enum(index) if !records.has_enum(index) => {
                return Err(LoadError::TypeNeeds {
                    what: Needs::EnumRecord,
                });
            }
            Type::Instance(index) if index as usize >= records.instance_count() => {
                return Err(LoadError::IndexOutOfRange {
                    what: IndexKind::Instance,
                });
            }
            _ => {}
        }
    }
    Ok(())
}
