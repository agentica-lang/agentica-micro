use alloc::vec::Vec;

use crate::limits::{MAX_TYPE_DEPTH, MAX_TYPES};
use crate::reader::Reader;
use crate::{IndexKind, Limit, LoadError, cost};

/// A type of the type table, used by typed JSON only. An operand of a
/// container is an earlier type; the operand of `Struct`, `Enum` and
/// `Instance` is an index into their own table. UInt64 and Float32 are
/// refused at load, so they have no variant.
///
/// The one place where the first fault differs from the C loader: kinds 17 and
/// 18 are refused at the kind byte, so `[UInt64, kind 22]` is
/// `LOAD-UNSUPPORTED-UINT64` here and `LOAD-TYPE-KIND` in C.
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

pub(crate) fn read(r: &mut Reader<'_>, struct_count: usize) -> Result<Vec<Type>, LoadError> {
    let count = r.count(1, "type")?;
    if count > MAX_TYPES {
        return Err(LoadError::TooMany { what: Limit::Types });
    }
    let mut types = r.table(count, cost::TYPE)?;
    let mut depths: Vec<u16> = r.table(count, cost::TYPE_DEPTH)?;
    for index in 0..count {
        let kind = r.u8()?;
        let (ty, depth) = match kind {
            0 => (Type::Int, 0),
            1 => (Type::Float, 0),
            2 => (Type::Bool, 0),
            3 => (Type::String, 0),
            4 | 5 | 7 | 8 | 21 => {
                let element = r.u32()?;
                let depth = nested_depth(&depths, index, element)?;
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
                let index = r.u32()?;
                if index as usize >= struct_count {
                    return Err(LoadError::IndexOutOfRange {
                        what: IndexKind::Struct,
                    });
                }
                (Type::Struct(index), 0)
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

/// The depth of a type that wraps `element`, which must come before `index`.
fn nested_depth(depths: &[u16], index: usize, element: u32) -> Result<u16, LoadError> {
    let element = element as usize;
    if element >= index {
        return Err(LoadError::TypeElement);
    }
    match depths.get(element) {
        Some(&depth) if depth < MAX_TYPE_DEPTH => Ok(depth.saturating_add(1)),
        Some(_) => Err(LoadError::TypeDepth),
        None => Err(LoadError::TypeElement),
    }
}
