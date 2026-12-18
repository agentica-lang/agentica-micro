//! The one home of the stable diagnostic codes, and the diagnostic type that
//! `format`, `builtins` and `vm` share.
#![no_std]
#![forbid(unsafe_code)]

use core::fmt;

/// One list makes the enum, `ALL` and `as_str`, so a code has one line and no
/// second table to forget. A code is part of the interface: tests and goldens
/// assert it, so a text never changes after it is merged.
macro_rules! codes {
    ($($variant:ident = $text:literal,)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Code {
            $($variant,)*
        }

        impl Code {
            pub const ALL: &'static [Code] = &[$(Code::$variant,)*];

            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Code::$variant => $text,)*
                }
            }

            /// The code that has this text.
            pub fn from_name(text: &str) -> Option<Code> {
                Self::ALL.iter().copied().find(|c| c.as_str() == text)
            }
        }
    };
}

codes! {
    LoadTruncated = "LOAD-TRUNCATED",
    LoadBadMagic = "LOAD-BAD-MAGIC",
    LoadBadUtf8 = "LOAD-BAD-UTF8",
    LoadFormatVersion = "LOAD-FORMAT-VERSION",
    LoadAgenticaVersion = "LOAD-AGENTICA-VERSION",
    LoadUnknownBuiltin = "LOAD-UNKNOWN-BUILTIN",
    LoadAmbiguousHostType = "LOAD-AMBIGUOUS-HOST-TYPE",
    LoadHostConflict = "LOAD-HOST-CONFLICT",
    LoadHostNestedMessage = "LOAD-HOST-NESTED-MESSAGE",
    LoadHostNestedResource = "LOAD-HOST-NESTED-RESOURCE",
    LoadFileTooLarge = "LOAD-FILE-TOO-LARGE",
    LoadTooMuchMemory = "LOAD-TOO-MUCH-MEMORY",
    LoadCountExceedsFile = "LOAD-COUNT-EXCEEDS-FILE",
    LoadNoSpans = "LOAD-NO-SPANS",
    LoadSpanSource = "LOAD-SPAN-SOURCE",
    LoadSpanPosition = "LOAD-SPAN-POSITION",
    LoadSpanOrder = "LOAD-SPAN-ORDER",
    LoadConstantKind = "LOAD-CONSTANT-KIND",
    LoadUnsupportedFloat32 = "LOAD-UNSUPPORTED-FLOAT32",
    LoadTooMany = "LOAD-TOO-MANY",
    LoadIndexOutOfRange = "LOAD-INDEX-OUT-OF-RANGE",
    LoadTypeKind = "LOAD-TYPE-KIND",
    LoadTypeElement = "LOAD-TYPE-ELEMENT",
    LoadTypeDepth = "LOAD-TYPE-DEPTH",
    LoadTypeNeeds = "LOAD-TYPE-NEEDS",
    LoadRecordOrder = "LOAD-RECORD-ORDER",
    LoadDuplicateJsonName = "LOAD-DUPLICATE-JSON-NAME",
    LoadJsonRoot = "LOAD-JSON-ROOT",
    LoadBuiltinEnum = "LOAD-BUILTIN-ENUM",
    LoadUpdateFields = "LOAD-UPDATE-FIELDS",
    LoadEmptySection = "LOAD-EMPTY-SECTION",
    LoadFieldDefault = "LOAD-FIELD-DEFAULT",
    LoadFunction = "LOAD-FUNCTION",
    LoadEntry = "LOAD-ENTRY",
    LoadTrailingBytes = "LOAD-TRAILING-BYTES",
    LoadInstruction = "LOAD-INSTRUCTION",
    LoadUnsupportedLazy = "LOAD-UNSUPPORTED-LAZY",
    RuntimeHeapLimit = "RUNTIME-HEAP-LIMIT",
    RuntimeDivisionByZero = "RUNTIME-DIVISION-BY-ZERO",
    RuntimeIndexOutOfRange = "RUNTIME-INDEX-OUT-OF-RANGE",
    RuntimeInvalidCharacter = "RUNTIME-INVALID-CHARACTER",
    RuntimeInvalidCount = "RUNTIME-INVALID-COUNT",
    RuntimeInvalidDuration = "RUNTIME-INVALID-DURATION",
    RuntimeInvalidNumber = "RUNTIME-INVALID-NUMBER",
    RuntimeInvalidRange = "RUNTIME-INVALID-RANGE",
    RuntimeCaseNoMatch = "RUNTIME-CASE-NO-MATCH",
    RuntimeKeyNotFound = "RUNTIME-KEY-NOT-FOUND",
    RuntimeEndOfInput = "RUNTIME-END-OF-INPUT",
    RuntimeHost = "RUNTIME-HOST",
    RuntimeInternal = "RUNTIME-INTERNAL",
    RuntimeJsonEncode = "RUNTIME-JSON-ENCODE",
    RuntimeIntegerOverflow = "RUNTIME-INTEGER-OVERFLOW",
    RuntimeStackOverflow = "RUNTIME-STACK-OVERFLOW",
    RuntimeTaskCancelled = "RUNTIME-TASK-CANCELLED",
    RuntimeTaskCrashed = "RUNTIME-TASK-CRASHED",
    RuntimeTaskAwaitCycle = "RUNTIME-TASK-AWAIT-CYCLE",
    RuntimeStepLimit = "RUNTIME-STEP-LIMIT",
    RuntimeTlsContextAlpn = "RUNTIME-TLS-CONTEXT-ALPN",
    RuntimeUnsupportedBuiltin = "RUNTIME-UNSUPPORTED-BUILTIN",
    RuntimeUnwrapError = "RUNTIME-UNWRAP-ERROR",
    RuntimeUnwrapNone = "RUNTIME-UNWRAP-NONE",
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
#[allow(clippy::disallowed_methods, clippy::disallowed_macros)]
mod tests {
    use super::*;

    /// The codes that the prelude of the pinned release raises with
    /// `__fail_arg` (`rg __fail_arg stdlib/prelude` of the tag).
    #[test]
    fn the_codes_of_the_pinned_prelude_are_known() {
        for name in ["RUNTIME-INVALID-COUNT", "RUNTIME-UNWRAP-NONE"] {
            assert_eq!(Code::from_name(name).map(Code::as_str), Some(name));
        }
        assert_eq!(Code::from_name("RUNTIME-NO-SUCH-CODE"), None);
    }

    #[test]
    fn codes_have_a_known_prefix_and_are_unique() {
        for (i, code) in Code::ALL.iter().enumerate() {
            let text = code.as_str();
            assert!(["LOAD-", "RUNTIME-"].iter().any(|p| text.starts_with(p)));
            assert!(
                !Code::ALL.iter().skip(i + 1).any(|c| c.as_str() == text),
                "{text}"
            );
        }
        assert_eq!(Code::RuntimeHeapLimit.as_str(), "RUNTIME-HEAP-LIMIT");
    }
}
