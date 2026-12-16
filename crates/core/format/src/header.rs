use crate::LoadError;
use crate::reader::Reader;
use crate::version::{FORMAT_VERSION, MAGIC, at_least_minimum};

#[derive(Debug, PartialEq, Eq)]
pub struct Header<'a> {
    pub format_version: u32,
    pub agentica_version: &'a str,
}

impl<'a> Header<'a> {
    /// Reads the header and refuses a file this VM does not read. The format
    /// version is checked before the string, since another format may lay the
    /// rest out differently.
    pub(crate) fn read(r: &mut Reader<'a>) -> Result<Self, LoadError> {
        if r.take(MAGIC.len())? != MAGIC {
            return Err(LoadError::BadMagic);
        }
        let format_version = r.u32()?;
        if format_version != FORMAT_VERSION {
            return Err(LoadError::FormatVersion {
                found: format_version,
            });
        }
        let agentica_version = r.str()?;
        if !at_least_minimum(agentica_version) {
            return Err(LoadError::AgenticaVersion);
        }
        Ok(Self {
            format_version,
            agentica_version,
        })
    }
}
