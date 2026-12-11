//! The diagnostic of a failed run as the one JSON line of `--json`, in the
//! shape of the C VM (`print_json` in `vm/diag.c`): `code`, `file`, `message`
//! and `range`, with the keys in that order. Stack frames are omitted.

use alloc::borrow::Cow;
use alloc::string::String;
use core::fmt::Write;

use micro_diag::{Code, Diagnostic, Span};

use super::Vm;

fn static_message(code: Code) -> &'static str {
    match code {
        Code::RuntimeIntegerOverflow => "Int result is outside the 64-bit range",
        Code::RuntimeDivisionByZero => "division by zero",
        Code::RuntimeTaskAwaitCycle => {
            "this await would wait for a task that is waiting for this task"
        }
        Code::RuntimeStepLimit => "execution step budget exhausted",
        Code::RuntimeStackOverflow => "call depth limit exceeded",
        Code::RuntimeInvalidNumber => "not a valid number",
        Code::RuntimeIndexOutOfRange => "index is out of range",
        Code::RuntimeInvalidCharacter => "invalid character",
        Code::RuntimeInvalidCount => "count is out of range",
        Code::RuntimeInvalidDuration => "sleep duration must be nonnegative",
        Code::RuntimeInvalidRange => "min must not be above max",
        Code::RuntimeCaseNoMatch => "no case arm matches the value",
        Code::RuntimeKeyNotFound => "key is not in the map",
        Code::RuntimeEndOfInput => "IO.gets reached the end of input",
        Code::RuntimeJsonEncode => "cannot encode a non-finite Float",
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

    /// The plain diagnostic with its source line and caret.
    pub fn diagnostic_text(&self, d: &Diagnostic) -> Cow<'static, str> {
        if d.code == Code::RuntimeHeapLimit {
            return Cow::Borrowed(
                "agentica: RUNTIME-HEAP-LIMIT: the program needs more memory than --max-heap allows\n",
            );
        }
        let mut out = String::new();
        let (file, start_line, start_column, end_line, end_column, source) = self.place(d);
        let _ = writeln!(
            out,
            "{file}:{start_line}:{start_column} error[{}]\n{}",
            d.code,
            self.message(d.code)
        );
        let offset = usize::try_from(start_line.saturating_sub(1)).unwrap_or(0);
        let line = source.split('\n').nth(offset).unwrap_or("");
        let line = line.strip_suffix('\r').unwrap_or(line);
        let gutter = out.len();
        let _ = write!(out, "\n{start_line}");
        let gutter = out.len().saturating_sub(gutter).saturating_sub(1);
        let _ = write!(out, " | {line}\n{:gutter$} | ", "");
        let start = usize::try_from(start_column.saturating_sub(1)).unwrap_or(0);
        let mut chars = line.chars();
        for _ in 0..start {
            out.push(if chars.next() == Some('\t') {
                '\t'
            } else {
                ' '
            });
        }
        let room = chars.count();
        let width = if start_line == end_line {
            usize::try_from(end_column.saturating_sub(start_column))
                .unwrap_or(room)
                .min(room)
        } else {
            room
        };
        for _ in 0..width.max(1) {
            out.push('^');
        }
        out.push('\n');
        Cow::Owned(out)
    }

    /// The source name and the range of the span of a diagnostic.
    fn place(&self, d: &Diagnostic) -> (&str, u32, u32, u32, u32, &str) {
        let span = d.span.unwrap_or(Span(0));
        let record = usize::try_from(span.0)
            .ok()
            .and_then(|i| self.program.spans.get(i));
        let source = record.and_then(|r| self.program.sources.get(usize::try_from(r.source).ok()?));
        let (file, text) = source.map_or(("", ""), |s| (s.name, s.text));
        let (sl, sc, el, ec) = record.map_or((0, 0, 0, 0), |r| {
            (r.start_line, r.start_column, r.end_line, r.end_column)
        });
        (file, sl, sc, el, ec, text)
    }

    /// The diagnostic line of a failure of this run, with its final newline.
    pub fn diagnostic_json(&self, d: &Diagnostic) -> Cow<'static, str> {
        if d.code == Code::RuntimeHeapLimit {
            return Cow::Borrowed(concat!(
                "{\"code\":\"RUNTIME-HEAP-LIMIT\",",
                "\"message\":\"the program needs more memory than --max-heap allows\"}\n"
            ));
        }
        let mut out = String::new();
        out.push_str("{\"code\":");
        put_json(&mut out, d.code.as_str());
        let (file, sl, sc, el, ec, _) = self.place(d);
        out.push_str(",\"file\":");
        put_json(&mut out, file);
        out.push_str(",\"message\":");
        put_json(&mut out, self.message(d.code));
        let _ = writeln!(
            out,
            ",\"range\":{{\"end\":{{\"column\":{ec},\"line\":{el}}},\"start\":{{\"column\":{sc},\"line\":{sl}}}}}}}"
        );
        Cow::Owned(out)
    }
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, clippy::disallowed_macros)]
mod tests {
    use super::*;

    #[test]
    fn text_is_escaped_as_the_c_vm_does() {
        let mut out = String::new();
        put_json(&mut out, "a\"b\\c\n\t\r\u{8}\u{c}\u{1}\u{7f}é");
        assert_eq!(out, "\"a\\\"b\\\\c\\n\\t\\r\\b\\f\\u0001\\u007fé\"");
    }
}
