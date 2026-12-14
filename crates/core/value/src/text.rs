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

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::disallowed_methods,
    clippy::disallowed_macros,
    clippy::indexing_slicing
)]
mod tests {
    use alloc::string::ToString;
    use alloc::vec::Vec;

    use super::*;

    /// The byte offset of each character, then the end, from `char_indices`.
    fn offsets(text: &str) -> Vec<usize> {
        text.char_indices()
            .map(|(at, _)| at)
            .chain([text.len()])
            .collect()
    }

    #[test]
    fn the_cursor_finds_each_offset_in_any_order() {
        let mixed = "aé€😀b\u{301}ñ～z";
        let n = mixed.chars().count();
        let rows: [(&str, &str, Vec<usize>); 6] = [
            ("forward", mixed, (0..=n).collect()),
            ("backward", mixed, (0..=n).rev().collect()),
            ("from the end", mixed, alloc::vec![n - 1, n - 2, 1, n]),
            ("jumps", mixed, alloc::vec![4, 1, 7, 2, 2, 8, 0, 5]),
            ("ascii", "hello", alloc::vec![0, 5, 3, 1]),
            ("empty", "", alloc::vec![0]),
        ];
        for (name, text, indexes) in rows {
            let value = Value::try_string(text).unwrap();
            let want = offsets(text);
            let mut cursor = TextCursor::default();
            for i in indexes {
                assert_eq!(cursor.offset(&value, i), Some(want[i]), "{name} {i}");
            }
            let past = text.chars().count() + 1;
            assert_eq!(cursor.offset(&value, past), None, "{name} past the end");
        }
    }

    #[test]
    fn a_text_freed_and_made_again_does_not_use_the_old_offset() {
        let mut cursor = TextCursor::default();
        let first = Value::try_string("ééééé").unwrap();
        assert_eq!(cursor.offset(&first, 4), Some(8));
        drop(first);
        for text in ["€€€€€", "aaaaé", "ééééé"] {
            let again = Value::try_string(text).unwrap();
            assert_eq!(cursor.offset(&again, 4), Some(offsets(text)[4]), "{text}");
            assert_eq!(cursor.offset(&again, 3), Some(offsets(text)[3]), "{text}");
        }
        let plain = Value::string("é€".to_string());
        assert_eq!(cursor.offset(&plain, 1), Some(2));
        assert_eq!(cursor.offset(&Value::int(1), 0), None);
    }
}
