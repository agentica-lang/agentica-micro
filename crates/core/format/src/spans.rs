use alloc::vec::Vec;

use crate::reader::Reader;
use crate::sources::LineChars;
use crate::{LoadError, Table, cost};

/// A place in a source: lines and columns count from 1, columns in characters.
/// The end is the column after the last character of the span.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpanRecord {
    pub source: u32,
    pub start_line: u32,
    pub start_column: u32,
    pub end_line: u32,
    pub end_column: u32,
}

#[allow(
    clippy::disallowed_methods,
    reason = "the loader reserves the table before filling it"
)]
pub(crate) fn read(r: &mut Reader<'_>, lines: &LineChars) -> Result<Vec<SpanRecord>, LoadError> {
    let count = r.count(20, Table::Span)?;
    if count == 0 {
        return Err(LoadError::NoSpans);
    }
    let mut spans = r.table(count, cost::SPAN)?;
    for _ in 0..count {
        let span = SpanRecord {
            source: r.u32()?,
            start_line: r.u32()?,
            start_column: r.u32()?,
            end_line: r.u32()?,
            end_column: r.u32()?,
        };
        check(&span, lines)?;
        spans.push(span);
    }
    Ok(spans)
}

fn check(span: &SpanRecord, lines: &LineChars) -> Result<(), LoadError> {
    if span.source as usize >= lines.sources() {
        return Err(LoadError::SpanSource);
    }
    let in_source = |line, column| match lines.of_line(span.source, line) {
        Some(chars) => (1..=chars.saturating_add(1)).contains(&column),
        None => false,
    };
    if !in_source(span.start_line, span.start_column) || !in_source(span.end_line, span.end_column)
    {
        return Err(LoadError::SpanPosition);
    }
    if (span.start_line, span.start_column) > (span.end_line, span.end_column) {
        return Err(LoadError::SpanOrder);
    }
    Ok(())
}
