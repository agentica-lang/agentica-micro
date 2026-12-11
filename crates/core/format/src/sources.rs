use alloc::vec::Vec;

use crate::reader::Reader;
use crate::{LoadError, Table, cost};

/// A source file of the program: its path as the compiler wrote it, and the
/// whole text. Both borrow the bytes of the `.agcb`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Source<'a> {
    pub name: &'a str,
    pub text: &'a str,
}

/// The length in characters of every line of every source, which is what a
/// span is checked against. Dropped once the spans are read.
pub(crate) struct LineChars(Vec<Vec<u32>>);

impl LineChars {
    /// The characters of line `line` (counted from 1) of source `source`.
    pub(crate) fn of_line(&self, source: u32, line: u32) -> Option<u32> {
        let lines = self.0.get(source as usize)?;
        let index = line.checked_sub(1)?;
        lines.get(index as usize).copied()
    }

    pub(crate) fn sources(&self) -> usize {
        self.0.len()
    }
}

#[allow(
    clippy::disallowed_methods,
    reason = "the loader reserves the table before filling it"
)]
pub(crate) fn read<'a>(r: &mut Reader<'a>) -> Result<(Vec<Source<'a>>, LineChars), LoadError> {
    let count = r.count(8, Table::Source)?;
    let mut sources = r.table(count, cost::SOURCE)?;
    let mut lines = r.reserve(count)?;
    for _ in 0..count {
        let source = Source {
            name: r.str()?,
            text: r.str()?,
        };
        // C keeps a copy of a name without its "./" prefix.
        if let Some(stored) = source.name.strip_prefix("./") {
            r.charge(cost::STRING_HEADER.saturating_add(stored.len()))?;
        }
        lines.push(line_chars(r, source.text)?);
        sources.push(source);
    }
    Ok((sources, LineChars(lines)))
}

#[allow(
    clippy::disallowed_methods,
    reason = "the loader reserves the table before filling it"
)]
fn line_chars(r: &mut Reader<'_>, text: &str) -> Result<Vec<u32>, LoadError> {
    let line_count = text
        .bytes()
        .filter(|&b| b == b'\n')
        .count()
        .saturating_add(1);
    let mut chars = r.table(line_count, cost::LINE)?;
    for line in text.split('\n') {
        chars.push(u32::try_from(line.chars().count()).unwrap_or(u32::MAX));
    }
    Ok(chars)
}
