//! The typed JSON records after the types (§18.3.2): the decodable structs,
//! each with its linked name and a type per field. A VM without typed JSON must
//! still check them to find the next section, but keeps nothing.

use alloc::vec::Vec;

use crate::reader::Reader;
use crate::{IndexKind, LoadError, RecordKind, Struct, Table, cost};

/// The records, as far as the loader needs them to check the types.
#[derive(Default)]
pub(crate) struct Records {
    structs: Vec<u32>,
}

impl Records {
    /// A `u32` count, then for each decodable struct its index (increasing),
    /// its linked name and a type per field. No linked name may repeat.
    pub(crate) fn read_structs<'a>(
        r: &mut Reader<'a>,
        structs: &[Struct<'a>],
        type_count: usize,
    ) -> Result<Self, LoadError> {
        let count = r.count(8, Table::DecodableStruct)?;
        let mut names: Vec<&str> = r.table(count, cost::POINTER)?;
        let mut indexes: Vec<u32> = r.reserve(count)?;
        for _ in 0..count {
            let index = r.u32()?;
            let target = structs
                .get(index as usize)
                .ok_or(LoadError::IndexOutOfRange {
                    what: IndexKind::Struct,
                })?;
            if indexes.last().is_some_and(|&last| index <= last) {
                return Err(LoadError::RecordOrder {
                    what: RecordKind::DecodableStructs,
                });
            }
            let name = r.str()?;
            names.push(name);
            if name.contains('[') && target.fields.len() != 1 {
                return Err(LoadError::JsonRoot);
            }
            skip_field_types(r, target.fields.len(), type_count)?;
            indexes.push(index);
        }
        reject_repeats(&mut names)?;
        Ok(Self { structs: indexes })
    }

    pub(crate) fn has_struct(&self, index: u32) -> bool {
        self.structs.binary_search(&index).is_ok()
    }
}

/// A type index per field, each in the type table. Nothing is kept.
fn skip_field_types(r: &mut Reader<'_>, count: usize, type_count: usize) -> Result<(), LoadError> {
    if count.saturating_mul(cost::INDEX) > r.left() {
        return Err(LoadError::CountExceedsFile {
            table: Table::FieldType,
        });
    }
    r.charge(count.saturating_mul(cost::INDEX))?;
    for _ in 0..count {
        if r.u32()? as usize >= type_count {
            return Err(LoadError::IndexOutOfRange {
                what: IndexKind::Type,
            });
        }
    }
    Ok(())
}

/// No two linked names may be equal.
fn reject_repeats(names: &mut [&str]) -> Result<(), LoadError> {
    names.sort_unstable();
    if names.windows(2).any(|pair| pair.first() == pair.get(1)) {
        return Err(LoadError::DuplicateJsonName);
    }
    Ok(())
}
