use core::fmt;

use micro_diag::Code;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadError {
    Truncated,
    BadMagic,
    BadUtf8,
    FormatVersion {
        found: u32,
    },
    AgenticaVersion,
    FileTooLarge,
    TooMuchMemory,
    /// A table claims more entries than the bytes left can hold.
    CountExceedsFile {
        table: &'static str,
    },
    NoSpans,
    SpanSource,
    SpanPosition,
    SpanOrder,
    ConstantKind {
        kind: u8,
    },
    UnsupportedUint64,
    UnsupportedFloat32,
}

impl LoadError {
    /// The stable code. Tests assert it, never the message.
    pub fn code(&self) -> Code {
        match self {
            Self::Truncated => Code::LoadTruncated,
            Self::BadMagic => Code::LoadBadMagic,
            Self::BadUtf8 => Code::LoadBadUtf8,
            Self::FormatVersion { .. } => Code::LoadFormatVersion,
            Self::AgenticaVersion => Code::LoadAgenticaVersion,
            Self::FileTooLarge => Code::LoadFileTooLarge,
            Self::TooMuchMemory => Code::LoadTooMuchMemory,
            Self::CountExceedsFile { .. } => Code::LoadCountExceedsFile,
            Self::NoSpans => Code::LoadNoSpans,
            Self::SpanSource => Code::LoadSpanSource,
            Self::SpanPosition => Code::LoadSpanPosition,
            Self::SpanOrder => Code::LoadSpanOrder,
            Self::ConstantKind { .. } => Code::LoadConstantKind,
            Self::UnsupportedUint64 => Code::LoadUnsupportedUint64,
            Self::UnsupportedFloat32 => Code::LoadUnsupportedFloat32,
        }
    }
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated => f.write_str("the file ends before a field does"),
            Self::BadMagic => f.write_str("not an .agcb file (the first four bytes are not AGCB)"),
            Self::BadUtf8 => f.write_str("a string of the file is not valid UTF-8"),
            Self::FormatVersion { found } => write!(
                f,
                "format version {found} is not supported; this VM reads {}",
                crate::version::FORMAT_VERSION
            ),
            Self::AgenticaVersion => write!(
                f,
                "compiled by another Agentica release; this VM reads {}",
                crate::version::AGENTICA_VERSION
            ),
            Self::FileTooLarge => f.write_str("the file is larger than 256 MiB"),
            Self::TooMuchMemory => f.write_str("the file needs too much memory to load"),
            Self::CountExceedsFile { table } => {
                write!(f, "the {table} count is more than the file can hold")
            }
            Self::NoSpans => f.write_str("the file has no span; span 0 is the program span"),
            Self::SpanSource => f.write_str("a span names a source that does not exist"),
            Self::SpanPosition => f.write_str("a span line or column is outside its source"),
            Self::SpanOrder => f.write_str("a span starts after it ends"),
            Self::ConstantKind { kind } => write!(f, "constant kind {kind} is not known"),
            Self::UnsupportedUint64 => f.write_str("UInt64 is not supported by this VM"),
            Self::UnsupportedFloat32 => f.write_str("Float32 is not supported by this VM"),
        }
    }
}

impl core::error::Error for LoadError {}
