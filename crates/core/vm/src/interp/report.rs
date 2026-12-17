//! The diagnostic of a failed run as the one JSON line of `--json`, in the
//! shape of the C VM (`print_json` in `vm/diag.c`): `code`, `file`, `message`
//! and `range`, with the keys in that order. Runtime diagnostics can include stack frames.

use alloc::borrow::Cow;
use alloc::string::String;
use core::fmt::{self, Write};

use micro_diag::{Code, Diagnostic, Span};

use micro_ports::Host;
use micro_value::Value;

use super::Vm;

const HEAP_DIAGNOSTIC: &str =
    "agentica: RUNTIME-HEAP-LIMIT: the program needs more memory than --max-heap allows\n";
const STACK_HEAD: usize = 15;
const STACK_TAIL: usize = 5;

#[derive(Default)]
struct CrashBuffer(String);

impl Write for CrashBuffer {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.0.try_reserve(text.len()).map_err(|_| fmt::Error)?;
        self.0.push_str(text);
        Ok(())
    }
}

fn heap_error(_: fmt::Error) -> Code {
    Code::RuntimeHeapLimit
}

fn write_flat(out: &mut impl Write, text: &str) -> fmt::Result {
    for chunk in text.split_inclusive(['\r', '\n']) {
        if let Some(line) = chunk.strip_suffix('\r') {
            out.write_str(line)?;
            out.write_str("\\r")?;
        } else if let Some(line) = chunk.strip_suffix('\n') {
            out.write_str(line)?;
            out.write_str("\\n")?;
        } else {
            out.write_str(chunk)?;
        }
    }
    Ok(())
}

fn stack_name(name: &str) -> &str {
    let name = name
        .strip_prefix('@')
        .and_then(|rest| rest.split_once("::"))
        .filter(|(prefix, rest)| {
            !prefix.is_empty() && !rest.is_empty() && prefix.bytes().all(|b| b.is_ascii_digit())
        })
        .map_or(name, |(_, name)| name);
    match name.split_once('@') {
        Some((kind @ ("block" | "lambda"), _)) => kind,
        _ => name,
    }
}

fn stack_label(text: &str) -> (&str, &str) {
    if text.len() <= 256 {
        (text, "")
    } else {
        (
            text.get(..text.floor_char_boundary(256)).unwrap_or(""),
            "...",
        )
    }
}

fn stack_flat(out: &mut impl Write, text: &str) -> fmt::Result {
    let (text, suffix) = stack_label(text);
    write_flat(out, text)?;
    out.write_str(suffix)
}

fn stack_json(out: &mut impl Write, text: &str) -> fmt::Result {
    let (text, suffix) = stack_label(text);
    put_json_parts(out, text, suffix)
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct StackEntry<'a> {
    function: usize,
    name: &'a str,
    place: (&'a str, u32, u32),
    tail: bool,
}

fn static_message(code: Code) -> &'static str {
    match code {
        Code::RuntimeIntegerOverflow => "Int result is outside the 64-bit range",
        Code::RuntimeDivisionByZero => "division by zero",
        Code::RuntimeTaskCancelled => "task was cancelled",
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
        Code::RuntimeHost => "host value does not match the registered signature",
        Code::RuntimeJsonEncode => "cannot encode a non-finite Float",
        Code::RuntimeUnsupportedBuiltin => "builtin is not supported by this VM",
        Code::RuntimeUnwrapError => "unwrap of an error Result",
        Code::RuntimeUnwrapNone => "unwrap! on none",
        _ => "internal error",
    }
}

fn put_json(out: &mut impl Write, text: &str) -> fmt::Result {
    put_json_parts(out, text, "")
}

fn put_json_parts(out: &mut impl Write, text: &str, suffix: &str) -> fmt::Result {
    out.write_char('"')?;
    for c in text.chars() {
        match c {
            '"' => out.write_str("\\\"")?,
            '\\' => out.write_str("\\\\")?,
            '\u{8}' => out.write_str("\\b")?,
            '\u{c}' => out.write_str("\\f")?,
            '\n' => out.write_str("\\n")?,
            '\r' => out.write_str("\\r")?,
            '\t' => out.write_str("\\t")?,
            c if c < ' ' || c == '\u{7f}' => write!(out, "\\u{:04x}", u32::from(c))?,
            c => out.write_char(c)?,
        }
    }
    out.write_str(suffix)?;
    out.write_char('"')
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
            return Cow::Borrowed(HEAP_DIAGNOSTIC);
        }
        let mut out = String::new();
        let _ = self.write_diagnostic(&mut out, d);
        Cow::Owned(out)
    }

    /// Writes the plain diagnostic, stopping when the writer refuses more text.
    pub fn write_diagnostic(&self, out: &mut impl Write, d: &Diagnostic) -> fmt::Result {
        if d.code == Code::RuntimeHeapLimit {
            return out.write_str(HEAP_DIAGNOSTIC);
        }
        self.write_plain(out, d, self.message(d.code), false)?;
        self.write_runtime_stack(out, d, false)
    }

    fn write_plain(
        &self,
        out: &mut impl Write,
        d: &Diagnostic,
        message: &str,
        worker: bool,
    ) -> fmt::Result {
        let (file, start_line, start_column, end_line, end_column, source) = self.place(d);
        let task = if worker { " in a task" } else { "" };
        writeln!(
            out,
            "{file}:{start_line}:{start_column} error[{}]{task}\n{}",
            d.code, message
        )?;
        let offset = usize::try_from(start_line.saturating_sub(1)).unwrap_or(0);
        let line = source.split('\n').nth(offset).unwrap_or("");
        let line = line.strip_suffix('\r').unwrap_or(line);
        let gutter = usize::try_from(start_line.checked_ilog10().unwrap_or(0).saturating_add(1))
            .unwrap_or(1);
        write!(out, "\n{start_line} | {line}\n{:gutter$} | ", "")?;
        let start = usize::try_from(start_column.saturating_sub(1)).unwrap_or(0);
        let mut chars = line.chars();
        for _ in 0..start {
            out.write_char(if chars.next() == Some('\t') {
                '\t'
            } else {
                ' '
            })?;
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
            out.write_char('^')?;
        }
        out.write_char('\n')
    }

    /// The source name and the range of the span of a diagnostic.
    fn place(&self, d: &Diagnostic) -> (&str, u32, u32, u32, u32, &str) {
        self.span_place(d.span.unwrap_or(Span(0)).0)
    }

    fn span_place(&self, span: u32) -> (&str, u32, u32, u32, u32, &str) {
        let record = usize::try_from(span)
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
        let _ = self.write_json(&mut out, d, self.message(d.code));
        let _ = self.write_runtime_stack(&mut out, d, true);
        out.push_str("}\n");
        Cow::Owned(out)
    }

    fn write_json(&self, out: &mut impl Write, d: &Diagnostic, message: &str) -> fmt::Result {
        out.write_str("{\"code\":")?;
        put_json(out, d.code.as_str())?;
        let (file, sl, sc, el, ec, _) = self.place(d);
        out.write_str(",\"file\":")?;
        put_json(out, file)?;
        out.write_str(",\"message\":")?;
        put_json(out, message)?;
        write!(
            out,
            ",\"range\":{{\"end\":{{\"column\":{ec},\"line\":{el}}},\"start\":{{\"column\":{sc},\"line\":{sl}}}}}"
        )
    }

    pub fn output_failure_diagnostic(&self, stdout: bool, json: bool, live: bool) -> String {
        let diagnostic = Diagnostic::new(Code::RuntimeInternal).at(Span(0));
        let message = if stdout {
            "cannot write to standard output"
        } else {
            "cannot write to standard error"
        };
        let mut out = String::new();
        if json {
            let _ = self.write_json(&mut out, &diagnostic, message);
        } else {
            let _ = self.write_plain(&mut out, &diagnostic, message, false);
        }
        if live {
            let _ = self.write_runtime_stack(&mut out, &diagnostic, json);
        }
        if json {
            out.push_str("}\n");
        }
        out
    }

    pub fn set_json_diagnostics(&mut self, enabled: bool) {
        self.json_diagnostics = enabled;
    }

    pub(super) fn crash_text(&self, d: &Diagnostic) -> Result<Value, Code> {
        let mut out = CrashBuffer::default();
        let (file, line, column, ..) = self.place(d);
        let mut render = || -> fmt::Result {
            write!(out, "task crashed: {} at ", d.code)?;
            write_flat(&mut out, file)?;
            write!(out, ":{line}:{column}: ")?;
            write_flat(&mut out, self.message(d.code))
        };
        render().map_err(heap_error)?;
        Value::try_string(&out.0).map_err(|_| Code::RuntimeHeapLimit)
    }

    fn stack_place(&self, span: u32) -> (&str, u32, u32) {
        let (file, line, column, ..) = self.span_place(span);
        (file, line, column)
    }

    fn stack_entries(&self, d: &Diagnostic) -> impl Iterator<Item = (StackEntry<'_>, usize)> {
        let mut frames = self
            .state
            .frames
            .iter()
            .rev()
            .filter_map(|frame| {
                let function = self.program.functions.get(frame.function)?;
                (!frame.native && !function.prelude).then_some((frame, function.name))
            })
            .enumerate()
            .map(|(index, (frame, name))| {
                let span = if index == 0 {
                    d.span.unwrap_or(Span(0)).0
                } else {
                    self.call_span(frame).unwrap_or(0)
                };
                StackEntry {
                    function: frame.function,
                    name: stack_name(name),
                    place: self.stack_place(span),
                    tail: frame.tail,
                }
            })
            .peekable();
        core::iter::from_fn(move || {
            let frame = frames.next()?;
            let mut repeat = 1usize;
            while frames.next_if_eq(&frame).is_some() {
                repeat = repeat.saturating_add(1);
            }
            Some((frame, repeat))
        })
    }

    fn json_place(
        out: &mut impl Write,
        place: (&str, u32, u32),
        name: Option<&str>,
    ) -> fmt::Result {
        let (file, line, column) = place;
        write!(out, "{{\"column\":{column},\"file\":")?;
        stack_json(out, file)?;
        if let Some(name) = name {
            out.write_str(",\"function\":")?;
            stack_json(out, name)?;
        }
        write!(out, ",\"line\":{line}")
    }

    fn write_runtime_stack(&self, out: &mut impl Write, d: &Diagnostic, json: bool) -> fmt::Result {
        let mut frames = self.stack_entries(d);
        if self.state.spawn_span.is_some()
            || frames.next().is_some_and(|(_, repeat)| repeat > 1)
            || frames.next().is_some()
        {
            self.write_stack(out, d, json)?;
        }
        Ok(())
    }

    fn write_stack(&self, out: &mut impl Write, d: &Diagnostic, json: bool) -> fmt::Result {
        let entries = self.stack_entries(d).count();
        let tail = entries.saturating_sub(STACK_TAIL);
        let cut = entries > STACK_HEAD.saturating_add(STACK_TAIL);
        let spawn = self.state.spawn_span.map(|span| self.stack_place(span));
        if entries != 0 {
            if json {
                if let Some(place) = spawn {
                    out.write_str(",\"spawned_at\":")?;
                    Self::json_place(out, place, None)?;
                    out.write_char('}')?;
                }
                out.write_str(",\"stack\":[")?;
            } else {
                out.write_str("  = stack, innermost first:\n")?;
            }
            let mut omitted = 0usize;
            for (index, (entry, repeat)) in self.stack_entries(d).enumerate() {
                if cut && (STACK_HEAD..tail).contains(&index) {
                    omitted = omitted.saturating_add(repeat);
                    continue;
                }
                if json {
                    if index != 0 {
                        out.write_char(',')?;
                    }
                    Self::json_place(out, entry.place, Some(entry.name))?;
                    if repeat > 1 {
                        write!(out, ",\"repeat\":{repeat}")?;
                    }
                    if entry.tail {
                        out.write_str(",\"tail\":true")?;
                    }
                    out.write_char('}')?;
                } else {
                    if cut && index == tail {
                        let plural = if omitted == 1 { "" } else { "s" };
                        writeln!(out, "    ... {omitted} frame{plural} not shown ...")?;
                    }
                    let (file, line, column) = entry.place;
                    out.write_str("    ")?;
                    stack_flat(out, entry.name)?;
                    out.write_str(" at ")?;
                    stack_flat(out, file)?;
                    write!(out, ":{line}:{column}")?;
                    if repeat > 1 {
                        write!(out, " ({repeat} times)")?;
                    }
                    if entry.tail {
                        out.write_str(" (after a tail call)")?;
                    }
                    out.write_char('\n')?;
                }
            }
            if json {
                out.write_char(']')?;
                if omitted != 0 {
                    write!(out, ",\"stack_omitted\":{omitted}")?;
                }
            } else if let Some((file, line, column)) = spawn {
                out.write_str("    task spawned at ")?;
                stack_flat(out, file)?;
                writeln!(out, ":{line}:{column}")?;
            }
        }
        Ok(())
    }

    pub(super) fn report_worker_crash(
        &self,
        host: &mut impl Host,
        d: &Diagnostic,
    ) -> Result<(), Code> {
        let mut out = CrashBuffer::default();
        let mut render = || -> fmt::Result {
            if self.json_diagnostics {
                self.write_json(&mut out, d, self.message(d.code))?;
                self.write_stack(&mut out, d, true)?;
                out.write_str(",\"task\":true}\n")
            } else {
                self.write_plain(&mut out, d, self.message(d.code), true)?;
                self.write_stack(&mut out, d, false)
            }
        };
        render().map_err(heap_error)?;
        host.write_notice(out.0.as_bytes());
        Ok(())
    }

    pub fn defer_task_summary(&mut self) {
        self.defer_task_summary = true;
    }

    pub fn task_summary(&self) -> Option<&str> {
        self.task_summary.as_deref()
    }

    pub(super) fn unobserved_summary(&self, count: u64, first: &str) -> Result<String, Code> {
        let mut out = CrashBuffer::default();
        let mut render = || -> fmt::Result {
            if self.json_diagnostics {
                write!(out, "{{\"unobserved_crashes\":{count},\"first\":")?;
                put_json(&mut out, first)?;
                out.write_str("}\n")
            } else {
                let crashes = if count == 1 {
                    "crash was"
                } else {
                    "crashes were"
                };
                writeln!(out, "{count} task {crashes} not observed; first: {first}")
            }
        };
        render().map_err(heap_error)?;
        Ok(out.0)
    }
}

#[cfg(test)]
#[allow(clippy::disallowed_methods, clippy::disallowed_macros)]
mod tests {
    use super::*;

    #[test]
    fn text_is_escaped_as_the_c_vm_does() {
        let mut out = String::new();
        let _ = put_json(&mut out, "a\"b\\c\n\t\r\u{8}\u{c}\u{1}\u{7f}é");
        assert_eq!(out, "\"a\\\"b\\\\c\\n\\t\\r\\b\\f\\u0001\\u007fé\"");
    }
}
