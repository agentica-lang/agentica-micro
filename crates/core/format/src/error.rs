use core::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadError {
    Truncated,
    BadMagic,
    BadUtf8,
    FormatVersion { found: u32 },
    AgenticaVersion,
}

impl LoadError {
    /// The stable code. Tests assert it, never the message.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Truncated => "LOAD-TRUNCATED",
            Self::BadMagic => "LOAD-BAD-MAGIC",
            Self::BadUtf8 => "LOAD-BAD-UTF8",
            Self::FormatVersion { .. } => "LOAD-FORMAT-VERSION",
            Self::AgenticaVersion => "LOAD-AGENTICA-VERSION",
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
