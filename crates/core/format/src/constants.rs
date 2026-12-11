use alloc::vec::Vec;

use crate::reader::Reader;
use crate::{LoadError, Table, cost};

/// A constant of the table. UInt64 (kind 8) and Float32 (kind 9) are refused
/// at load, so they have no variant.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Constant<'a> {
    Void,
    Nil,
    Bool(bool),
    Int(i64),
    Float(f64),
    String(&'a str),
    Bytes(&'a [u8]),
}

#[allow(
    clippy::disallowed_methods,
    reason = "the loader reserves the table before filling it"
)]
pub(crate) fn read<'a>(r: &mut Reader<'a>) -> Result<Vec<Constant<'a>>, LoadError> {
    let count = r.count(1, Table::Constant)?;
    let mut constants = r.table(count, cost::CONSTANT)?;
    for _ in 0..count {
        constants.push(constant(r)?);
    }
    Ok(constants)
}

fn constant<'a>(r: &mut Reader<'a>) -> Result<Constant<'a>, LoadError> {
    match r.u8()? {
        0 => Ok(Constant::Void),
        1 => Ok(Constant::Nil),
        2 => Ok(Constant::Bool(false)),
        3 => Ok(Constant::Bool(true)),
        4 => Ok(Constant::Int(r.i64()?)),
        5 => Ok(Constant::Float(f64::from_bits(r.u64()?))),
        6 => Ok(Constant::String(r.str()?)),
        7 => Ok(Constant::Bytes(r.bytes()?)),
        8 => Err(LoadError::UnsupportedUint64),
        9 => Err(LoadError::UnsupportedFloat32),
        kind => Err(LoadError::ConstantKind { kind }),
    }
}
