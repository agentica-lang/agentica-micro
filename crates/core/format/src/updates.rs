use alloc::vec::Vec;

use crate::reader::Reader;
use crate::{LoadError, Struct, cost};

/// A struct update (`STRUCT_WITH`): the struct and the fields it overwrites,
/// strictly increasing and below the field count of the struct.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Update {
    pub struct_index: u32,
    pub fields: Vec<u32>,
}

pub(crate) fn read(r: &mut Reader<'_>, structs: &[Struct<'_>]) -> Result<Vec<Update>, LoadError> {
    let count = r.count(8, "struct update")?;
    let mut updates = r.table(count, cost::UPDATE)?;
    for _ in 0..count {
        let struct_index = r.u32()?;
        let target = structs
            .get(struct_index as usize)
            .ok_or(LoadError::IndexOutOfRange { what: "struct" })?;
        let field_count = r.count(4, "updated field")?;
        if field_count == 0 || field_count > target.fields.len() {
            return Err(LoadError::UpdateFields { what: "count" });
        }
        let mut fields: Vec<u32> = r.table(field_count, cost::INDEX)?;
        for _ in 0..field_count {
            let field = r.u32()?;
            if field as usize >= target.fields.len() {
                return Err(LoadError::UpdateFields { what: "field" });
            }
            if fields.last().is_some_and(|&last| field <= last) {
                return Err(LoadError::UpdateFields { what: "order" });
            }
            fields.push(field);
        }
        updates.push(Update {
            struct_index,
            fields,
        });
    }
    Ok(updates)
}
