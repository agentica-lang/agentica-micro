//! The diagnostic of a failed run as the one JSON line of `--json`, in the
//! shape of the C VM (`print_json` in `vm/diag.c`): `code`, `file`, `message`
//! and `range`, with the keys in that order. The `stack` member comes with the
//! stack traces of phase 5, so a failure in a nested call has none yet and the
//! line is the C VM's only for a single frame.

use alloc::string::String;
use core::fmt::Write;

use micro_diag::{Code, Diagnostic, Span};

use super::Vm;

/// The message of a code, as the C VM words it. `RUNTIME-INTERNAL`,
/// `RUNTIME-INDEX-OUT-OF-RANGE`, `RUNTIME-INVALID-CHARACTER` and
/// `RUNTIME-INVALID-COUNT` have many messages there (a slice names its bounds,
/// `String.code` its one character, `to_a` its limit); this VM has one,
/// worded to fit every site.
fn static_message(code: Code) -> &'static str {
    match code {
        Code::RuntimeIntegerOverflow => "Int result is outside the 64-bit range",
        Code::RuntimeDivisionByZero => "division by zero",
        Code::RuntimeStepLimit => "execution step budget exhausted",
        Code::RuntimeStackOverflow => "call depth limit exceeded",
        Code::RuntimeInvalidNumber => "not a valid number",
        Code::RuntimeIndexOutOfRange => "index is out of range",
        Code::RuntimeInvalidCharacter => "invalid character",
        Code::RuntimeInvalidCount => "count is out of range",
        Code::RuntimeInvalidRange => "min must not be above max",
        Code::RuntimeCaseNoMatch => "no case arm matches the value",
        Code::RuntimeKeyNotFound => "key is not in the map",
        Code::RuntimeEndOfInput => "IO.gets reached the end of input",
        Code::RuntimeHeapLimit => "heap limit exceeded",
        Code::RuntimeUnsupportedBuiltin => "builtin is not supported by this VM",
        Code::RuntimeUnwrapError => "unwrap of an error Result",
        Code::RuntimeUnwrapNone => "unwrap! on none",
        _ => "internal error",
    }
}

fn put_json(out: &mut String, text: &str) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c < ' ' || c == '\u{7f}' => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

impl Vm<'_> {
    /// The message of a failure: the words of the code, or the ones that the
    /// failed instruction wrote down.
    fn message(&self, code: Code) -> &str {
        match (&self.note, code) {
            (Some(note), _) => note,
            _ => static_message(code),
        }
    }

    /// The plain diagnostic of a failure: `file:line:column error[CODE]` and
    /// the message. The source excerpt and caret of the C VM are not printed.
    pub fn diagnostic_text(&self, d: &Diagnostic) -> String {
        let (file, start_line, start_column, ..) = self.place(d);
        let mut out = String::new();
        let _ = writeln!(
            out,
            "{file}:{start_line}:{start_column} error[{}]\n{}",
            d.code,
            self.message(d.code)
        );
        out
    }

    /// The source name and the range of the span of a diagnostic.
    fn place(&self, d: &Diagnostic) -> (&str, u32, u32, u32, u32) {
        let span = d.span.unwrap_or(Span(0));
        let record = usize::try_from(span.0)
            .ok()
            .and_then(|i| self.program.spans.get(i));
        let file = record
            .and_then(|r| self.program.sources.get(usize::try_from(r.source).ok()?))
            .map_or("", |s| s.name);
        let (sl, sc, el, ec) = record.map_or((0, 0, 0, 0), |r| {
            (r.start_line, r.start_column, r.end_line, r.end_column)
        });
        (file, sl, sc, el, ec)
    }

    /// The diagnostic line of a failure of this run, with its final newline.
    pub fn diagnostic_json(&self, d: &Diagnostic) -> String {
        let (file, sl, sc, el, ec) = self.place(d);
        let mut out = String::new();
        out.push_str("{\"code\":");
        put_json(&mut out, d.code.as_str());
        out.push_str(",\"file\":");
        put_json(&mut out, file);
        out.push_str(",\"message\":");
        put_json(&mut out, self.message(d.code));
        let _ = writeln!(
            out,
            ",\"range\":{{\"end\":{{\"column\":{ec},\"line\":{el}}},\"start\":{{\"column\":{sc},\"line\":{sl}}}}}}}"
        );
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_escaped_as_the_c_vm_does() {
        let mut out = String::new();
        put_json(&mut out, "a\"b\\c\n\t\r\u{8}\u{c}\u{1}\u{7f}é");
        assert_eq!(out, "\"a\\\"b\\\\c\\n\\t\\r\\b\\f\\u0001\\u007fé\"");
    }
}
