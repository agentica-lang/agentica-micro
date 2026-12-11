use alloc::vec::Vec;

use crate::limits::MAX_FIELDS;
use crate::reader::Reader;
use crate::{Limit, LoadError, Table, cost};

/// A struct of the program: its name and the names of its fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Struct<'a> {
    pub name: &'a str,
    pub fields: Vec<&'a str>,
}

#[allow(
    clippy::disallowed_methods,
    reason = "the loader reserves the table before filling it"
)]
pub(crate) fn read<'a>(r: &mut Reader<'a>) -> Result<Vec<Struct<'a>>, LoadError> {
    let count = r.count(8, Table::Struct)?;
    let mut structs = r.table(count, cost::STRUCT)?;
    for _ in 0..count {
        let name = r.str()?;
        let field_count = r.count(4, Table::Field)?;
        if field_count > MAX_FIELDS {
            return Err(LoadError::TooMany {
                what: Limit::Fields,
            });
        }
        let mut fields = r.table(field_count, cost::POINTER)?;
        for _ in 0..field_count {
            fields.push(r.str()?);
        }
        structs.push(Struct { name, fields });
    }
    Ok(structs)
}
