//! Where a call is, for the code that makes an `Error` (`agc_error_location`)
//! and for the span of a runtime failure (`report_span` of `vm/interp.c`): a
//! prelude function runs with spans that tell the user nothing, so the place
//! the user knows is the call of the outermost prelude frame, in the frame
//! below it.

use alloc::string::String;
use core::fmt::Write;

use micro_diag::Code;
use micro_format::Op;

use super::{Fault, Frame, Vm};

/// The most prelude or native frames that `place` passes over before it gives
/// up with an empty place: the walk charges nothing, so it must not grow with
/// the stack.
const SKIPS: usize = 16;

impl Vm<'_> {
    /// The span of the call that `frame` is in: its last instruction run.
    pub(super) fn call_span(&self, frame: &Frame) -> Option<u32> {
        let function = self.program.functions.get(frame.function)?;
        let last = function.instruction_count().checked_sub(1);
        match last {
            None => Some(function.span),
            Some(last) => function.span_of(frame.pc.saturating_sub(1).min(last)),
        }
    }

    fn is_prelude(&self, frame: &Frame) -> bool {
        !frame.native
            && self
                .program
                .functions
                .get(frame.function)
                .is_some_and(|f| f.prelude)
    }

    /// `path:line:column` of the innermost frame that is neither native nor
    /// prelude, or empty when there is none within `SKIPS` frames. The text is
    /// asked of the heap first.
    pub(super) fn call_place(&self) -> Result<String, Fault> {
        let mut text = String::new();
        let frame = self
            .state
            .frames
            .iter()
            .rev()
            .take(SKIPS.saturating_add(1))
            .find(|f| !f.native && !self.is_prelude(f));
        let record = frame
            .and_then(|f| self.call_span(f))
            .and_then(|span| self.program.spans.get(usize::try_from(span).ok()?));
        let Some(record) = record else {
            return Ok(text);
        };
        let source = usize::try_from(record.source)
            .ok()
            .and_then(|i| self.program.sources.get(i));
        let Some(source) = source else {
            return Ok(text);
        };
        let name = source.name.strip_prefix("./").unwrap_or(source.name);
        text.try_reserve(name.len().saturating_add(24))
            .map_err(|_| Code::RuntimeHeapLimit)?;
        let _ = write!(
            text,
            "{}:{}:{}",
            name, record.start_line, record.start_column
        );
        Ok(text)
    }

    /// A frame of a run of prelude frames: a prelude function, or a native
    /// frame that a prelude function called.
    fn in_prelude_run(&self, at: usize) -> bool {
        let Some(frame) = self.state.frames.get(at) else {
            return false;
        };
        if !frame.native {
            return self.is_prelude(frame);
        }
        let below = at.checked_sub(1).and_then(|i| self.state.frames.get(i));
        below.is_some_and(|f| !f.native && self.is_prelude(f))
    }

    /// The span a failure is reported at: `span` in the user's code; in a
    /// prelude function, the call the user wrote, or its argument `argument`
    /// when it is not negative and the call is a `CALL` of the function with
    /// argument spans.
    pub(super) fn reported(&self, span: u32, argument: i64) -> u32 {
        let Some(top) = self.state.frames.len().checked_sub(1) else {
            return span;
        };
        if !self.in_prelude_run(top) {
            return span;
        }
        let mut outer = top;
        while let Some(below) = outer.checked_sub(1).filter(|&i| self.in_prelude_run(i)) {
            outer = below;
        }
        let Some(below) = outer.checked_sub(1) else {
            return span;
        };
        let Some(caller) = self.state.frames.get(below) else {
            return span;
        };
        if caller.native {
            return self.native_span(below).unwrap_or(span);
        }
        let Some(call) = self.call_span(caller) else {
            return span;
        };
        let function = self.program.functions.get(caller.function);
        let instruction = function.and_then(|f| f.instruction(caller.pc.checked_sub(1)?));
        let callee = self.state.frames.get(outer);
        let by_argument = argument >= 0
            && matches!((instruction, callee), (Some(i), Some(c))
            if !c.tail
                && i.op == Op::Call
                && usize::try_from(i.bx()) == Ok(c.function)
                && self.program.functions.get(c.function).is_some_and(|f| {
                    u64::try_from(argument).is_ok_and(|a| a < u64::from(f.params))
                }));
        if by_argument {
            return call
                .saturating_add(1)
                .saturating_add(u32::try_from(argument).unwrap_or(0));
        }
        call
    }
}
