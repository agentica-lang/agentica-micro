use alloc::vec::Vec;

use crate::reader::Reader;
use crate::{Constant, Header, LoadError, Source, SpanRecord, constants, sources, spans};

/// The file up to its constants: header, sources, spans and constants, each
/// checked. The reader, with the budget that is left, stays in the value, so
/// the later sections continue the same budget.
#[derive(Debug)]
pub struct Head<'a> {
    pub header: Header<'a>,
    pub sources: Vec<Source<'a>>,
    pub spans: Vec<SpanRecord>,
    pub constants: Vec<Constant<'a>>,
    reader: Reader<'a>,
}

impl<'a> Head<'a> {
    /// Reads and checks the sections in file order, charging the memory budget
    /// of the load (4 times the file plus 1 MiB) before each table.
    pub fn parse(bytes: &'a [u8]) -> Result<Self, LoadError> {
        let mut r = Reader::new(bytes)?;
        let header = Header::read(&mut r)?;
        let (sources, lines) = sources::read(&mut r)?;
        let spans = spans::read(&mut r, &lines)?;
        let constants = constants::read(&mut r)?;
        Ok(Self {
            header,
            sources,
            spans,
            constants,
            reader: r,
        })
    }

    /// The bytes after the constants: the sections not read yet.
    pub fn rest(&self) -> &'a [u8] {
        self.reader.rest()
    }
}
