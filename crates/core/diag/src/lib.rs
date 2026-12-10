//! The one home of the stable diagnostic codes, and the diagnostic type that
//! `format`, `builtins` and `vm` share.
#![no_std]
#![forbid(unsafe_code)]

use core::fmt;

/// A code is part of the interface: tests and goldens assert it. Add a variant
/// here, in `ALL`, in `as_str` and in the table of the test below.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Code {
    LoadTruncated,
    LoadBadMagic,
    LoadBadUtf8,
    LoadFormatVersion,
    LoadAgenticaVersion,
    RuntimeHeapLimit,
    ProfileUnsupportedBuiltin,
}

impl Code {
    pub const ALL: &'static [Code] = &[
        Code::LoadTruncated,
        Code::LoadBadMagic,
        Code::LoadBadUtf8,
        Code::LoadFormatVersion,
        Code::LoadAgenticaVersion,
        Code::RuntimeHeapLimit,
        Code::ProfileUnsupportedBuiltin,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Code::LoadTruncated => "LOAD-TRUNCATED",
            Code::LoadBadMagic => "LOAD-BAD-MAGIC",
            Code::LoadBadUtf8 => "LOAD-BAD-UTF8",
            Code::LoadFormatVersion => "LOAD-FORMAT-VERSION",
            Code::LoadAgenticaVersion => "LOAD-AGENTICA-VERSION",
            Code::RuntimeHeapLimit => "RUNTIME-HEAP-LIMIT",
            Code::ProfileUnsupportedBuiltin => "PROFILE-UNSUPPORTED-BUILTIN",
        }
    }
}

impl fmt::Display for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// An index into the span table of the program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Diagnostic {
    pub code: Code,
    pub span: Option<Span>,
}

impl Diagnostic {
    pub const fn new(code: Code) -> Self {
        Self { code, span: None }
    }

    pub const fn at(self, span: Span) -> Self {
        Self {
            span: Some(span),
            ..self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The strings are the contract with the goldens; a rename must fail here.
    const TABLE: &[(Code, &str)] = &[
        (Code::LoadTruncated, "LOAD-TRUNCATED"),
        (Code::LoadBadMagic, "LOAD-BAD-MAGIC"),
        (Code::LoadBadUtf8, "LOAD-BAD-UTF8"),
        (Code::LoadFormatVersion, "LOAD-FORMAT-VERSION"),
        (Code::LoadAgenticaVersion, "LOAD-AGENTICA-VERSION"),
        (Code::RuntimeHeapLimit, "RUNTIME-HEAP-LIMIT"),
        (
            Code::ProfileUnsupportedBuiltin,
            "PROFILE-UNSUPPORTED-BUILTIN",
        ),
    ];

    #[test]
    fn codes_are_stable_and_listed() {
        assert_eq!(Code::ALL.len(), TABLE.len());
        for (code, text) in TABLE {
            assert!(Code::ALL.contains(code), "{text} is not in ALL");
            assert_eq!(code.as_str(), *text);
        }
    }

    #[test]
    fn codes_have_a_known_prefix_and_are_unique() {
        for (i, code) in Code::ALL.iter().enumerate() {
            let text = code.as_str();
            assert!(
                ["LOAD-", "RUNTIME-", "PROFILE-"]
                    .iter()
                    .any(|p| text.starts_with(p)),
                "{text}: unknown prefix"
            );
            let repeated = Code::ALL.iter().skip(i + 1).any(|c| c.as_str() == text);
            assert!(!repeated, "{text} is repeated");
        }
    }

    #[test]
    fn a_diagnostic_carries_an_optional_span() {
        let d = Diagnostic::new(Code::RuntimeHeapLimit);
        assert_eq!(d.span, None);
        assert_eq!(d.at(Span(3)).span, Some(Span(3)));
    }
}
