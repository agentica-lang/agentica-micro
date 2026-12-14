//! The byte offset of a character of a String, as `vm/strings.c` finds it: an
//! ASCII text indexes by byte; any other walks from its start, its end or the
//! last offset found, whichever is nearest, so a loop over the characters in
//! order walks each one once.

use alloc::rc::{Rc, Weak};
use alloc::string::String;

use crate::value::{Repr, Value};

/// The last character index found and its byte offset, in the text it holds
/// weakly: a text that is gone cannot match, and its memory is not reused
/// while the cursor points at it.
#[derive(Debug, Default)]
pub struct TextCursor {
    text: Weak<String>,
    index: usize,
    offset: usize,
}

impl TextCursor {
    /// The byte offset of character `index` of the String `value`; `index`
    /// may be its length (the end). `None` past the end or for another kind.
    pub fn offset(&mut self, value: &Value, index: usize) -> Option<usize> {
        let chars = value.chars()?;
        let text = value.as_str()?;
        if index > chars {
            return None;
        }
        if text.len() == chars {
            return Some(index);
        }
        let mut from = (0, 0);
        let mut cost = index;
        if chars.checked_sub(index)? < cost {
            from = (chars, text.len());
            cost = chars.checked_sub(index)?;
        }
        let shared = match &value.0 {
            Repr::OwnedString(rc, _) => Some(rc),
            _ => None,
        };
        if let Some(rc) = shared
            && core::ptr::eq(self.text.as_ptr(), Rc::as_ptr(rc))
            && self.index.abs_diff(index) < cost
        {
            from = (self.index, self.offset);
        }
        let offset = walk(text, from, index)?;
        if let Some(rc) = shared {
            *self = Self {
                text: Rc::downgrade(rc),
                index,
                offset,
            };
        }
        Some(offset)
    }
}

/// From character `at.0`, at byte `at.1`, to character `index`.
fn walk(text: &str, at: (usize, usize), index: usize) -> Option<usize> {
    let (from, offset) = at;
    if index >= from {
        let rest = text.get(offset..)?;
        let steps = index.checked_sub(from)?;
        return Some(match rest.char_indices().nth(steps) {
            Some((at, _)) => offset.checked_add(at)?,
            None => text.len(),
        });
    }
    let steps = from.checked_sub(index)?.checked_sub(1)?;
    let (at, _) = text.get(..offset)?.char_indices().rev().nth(steps)?;
    Some(at)
}
