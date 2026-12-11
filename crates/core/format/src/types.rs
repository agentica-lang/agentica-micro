use alloc::vec::Vec;

use crate::limits::{MAX_TYPE_DEPTH, MAX_TYPES};
use crate::reader::Reader;
use crate::{IndexKind, Limit, LoadError, Table, cost};

/// A type of the type table, used by typed JSON only. An operand of a
/// container is an earlier type; the operand of `Struct`, `Enum` and
/// `Instance` is an index into their own table. UInt64 and Float32 are
/// refused at load, so they have no variant.
///
/// The first fault differs from the C loader after a kind 17 or 18: they are
/// refused at the kind byte, so any later fault, for example
/// `[UInt64, kind 22]`, is `LOAD-UNSUPPORTED-UINT64` here and
/// `LOAD-TYPE-KIND` in C.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Type {
    Int,
    Float,
    Bool,
    String,
    List(u32),
    Map(u32),
    Struct(u32),
    JsonField(u32),
    Optional(u32),
    Enum(u32),
    Instance(u32),
    Int8,
    Int16,
    Int32,
    UInt8,
    UInt16,
    UInt32,
    Bytes,
    Nil,
    IntMap(u32),
}

#[allow(
    clippy::disallowed_methods,
    reason = "the loader reserves the table before filling it"
)]
pub(crate) fn read(r: &mut Reader<'_>, struct_count: usize) -> Result<Vec<Type>, LoadError> {
    let count = r.count(1, Table::Type)?;
    if count > MAX_TYPES {
        return Err(LoadError::TooMany { what: Limit::Types });
    }
    let mut types = r.table(count, cost::TYPE)?;
    let mut depths: Vec<u16> = r.table(count, cost::TYPE_DEPTH)?;
    for _ in 0..count {
        let kind = r.u8()?;
        let (ty, depth) = match kind {
            0 => (Type::Int, 0),
            1 => (Type::Float, 0),
            2 => (Type::Bool, 0),
            3 => (Type::String, 0),
            4 | 5 | 7 | 8 | 21 => {
                let element = r.u32()?;
                let depth = nested_depth(&depths, element)?;
                let ty = match kind {
                    4 => Type::List(element),
                    5 => Type::Map(element),
                    7 => Type::JsonField(element),
                    8 => Type::Optional(element),
                    _ => Type::IntMap(element),
                };
                (ty, depth)
            }
            6 => {
                let struct_index = r.u32()?;
                if struct_index as usize >= struct_count {
                    return Err(LoadError::IndexOutOfRange {
                        what: IndexKind::Struct,
                    });
                }
                (Type::Struct(struct_index), 0)
            }
            9 => (Type::Enum(r.u32()?), 0),
            10 => (Type::Instance(r.u32()?), 0),
            11 => (Type::Int8, 0),
            12 => (Type::Int16, 0),
            13 => (Type::Int32, 0),
            14 => (Type::UInt8, 0),
            15 => (Type::UInt16, 0),
            16 => (Type::UInt32, 0),
            17 => return Err(LoadError::UnsupportedUint64),
            18 => return Err(LoadError::UnsupportedFloat32),
            19 => (Type::Bytes, 0),
            20 => (Type::Nil, 0),
            kind => return Err(LoadError::TypeKind { kind }),
        };
        types.push(ty);
        depths.push(depth);
    }
    Ok(types)
}

/// The depth of a type that wraps `element`, which must be an earlier type:
/// `depths` holds exactly the types read so far.
fn nested_depth(depths: &[u16], element: u32) -> Result<u16, LoadError> {
    let &depth = depths.get(element as usize).ok_or(LoadError::TypeElement)?;
    if depth < MAX_TYPE_DEPTH {
        Ok(depth.saturating_add(1))
    } else {
        Err(LoadError::TypeDepth)
    }
}

/// The least and the greatest value of a narrow integer type.
pub(crate) fn narrow_range(ty: Type) -> Option<(i64, i64)> {
    match ty {
        Type::Int8 => Some((i64::from(i8::MIN), i64::from(i8::MAX))),
        Type::Int16 => Some((i64::from(i16::MIN), i64::from(i16::MAX))),
        Type::Int32 => Some((i64::from(i32::MIN), i64::from(i32::MAX))),
        Type::UInt8 => Some((0, i64::from(u8::MAX))),
        Type::UInt16 => Some((0, i64::from(u16::MAX))),
        Type::UInt32 => Some((0, i64::from(u32::MAX))),
        _ => None,
    }
}
