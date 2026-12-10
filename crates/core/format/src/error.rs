use core::fmt;

use micro_diag::Code;

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum LoadError {
    Truncated,
    BadMagic,
    BadUtf8,
    FormatVersion { found: u32 },
    AgenticaVersion,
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
        }
    }
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated => f.write_str("the file ends before the header does"),
            Self::BadMagic => f.write_str("not an .agcb file (the first four bytes are not AGCB)"),
            Self::BadUtf8 => f.write_str("a string of the header is not valid UTF-8"),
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
        }
    }
}

impl core::error::Error for LoadError {}
