use alloc::vec::Vec;
use core::fmt;

use crate::{LoadError, cost};

/// The largest file the loader reads (`AGC_MAX_FILE_BYTES` upstream).
pub const MAX_FILE_BYTES: usize = 256 * 1024 * 1024;

const BUDGET_FILE_FACTOR: u64 = 4;
const BUDGET_EXTRA: u64 = 1 << 20;

/// A cursor over the file with the memory budget of the load. Every read is
/// bounds checked, and every allocation the C loader would make is charged
/// first (`cost.rs`).
#[derive(Clone)]
pub(crate) struct Reader<'a> {
    rest: &'a [u8],
    budget: u64,
}

impl fmt::Debug for Reader<'_> {
    /// The lengths only: a derived `Debug` would print the whole file.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Reader")
            .field("left", &self.rest.len())
            .field("budget", &self.budget)
            .finish()
    }
}

impl<'a> Reader<'a> {
    /// The budget is 4 times the file plus 1 MiB. A file over the limit is
    /// refused here, before a byte is read.
    pub(crate) fn new(bytes: &'a [u8]) -> Result<Self, LoadError> {
        if bytes.len() > MAX_FILE_BYTES {
            return Err(LoadError::FileTooLarge);
        }
        let len = u64::try_from(bytes.len()).map_err(|_| LoadError::FileTooLarge)?;
        Ok(Self {
            rest: bytes,
            budget: len
                .saturating_mul(BUDGET_FILE_FACTOR)
                .saturating_add(BUDGET_EXTRA),
        })
    }

    pub(crate) fn rest(&self) -> &'a [u8] {
        self.rest
    }

    /// The count of bytes not read yet.
    pub(crate) fn left(&self) -> usize {
        self.rest.len()
    }

    pub(crate) fn take(&mut self, n: usize) -> Result<&'a [u8], LoadError> {
        let (head, tail) = self.rest.split_at_checked(n).ok_or(LoadError::Truncated)?;
        self.rest = tail;
        Ok(head)
    }

    pub(crate) fn u8(&mut self) -> Result<u8, LoadError> {
        match self.take(1)? {
            [byte] => Ok(*byte),
            _ => Err(LoadError::Truncated),
        }
    }

    pub(crate) fn u32(&mut self) -> Result<u32, LoadError> {
        let bytes = self.take(4)?.try_into().map_err(|_| LoadError::Truncated)?;
        Ok(u32::from_le_bytes(bytes))
    }

    pub(crate) fn u64(&mut self) -> Result<u64, LoadError> {
        let bytes = self.take(8)?.try_into().map_err(|_| LoadError::Truncated)?;
        Ok(u64::from_le_bytes(bytes))
    }

    pub(crate) fn i64(&mut self) -> Result<i64, LoadError> {
        Ok(i64::from_le_bytes(self.u64()?.to_le_bytes()))
    }

    /// A `u32` byte length, then UTF-8 bytes. Charged as the C loader's copy
    /// of it, although this one borrows from the file.
    pub(crate) fn str(&mut self) -> Result<&'a str, LoadError> {
        let len = self.u32()? as usize;
        let text = core::str::from_utf8(self.take(len)?).map_err(|_| LoadError::BadUtf8)?;
        self.charge(cost::STRING_HEADER.saturating_add(len))?;
        Ok(text)
    }

    /// A `u32` length, then that many bytes of any content. The empty one costs
    /// nothing, as in C.
    pub(crate) fn bytes(&mut self) -> Result<&'a [u8], LoadError> {
        let len = self.u32()? as usize;
        let bytes = self.take(len)?;
        if len > 0 {
            self.charge(cost::BYTES_HEADER.saturating_add(len))?;
        }
        Ok(bytes)
    }

    /// The `u32` count of a table. It fails unless `count * min_entry` bytes
    /// are left, so a hostile count is refused before anything is allocated.
    pub(crate) fn count(
        &mut self,
        min_entry: u32,
        table: &'static str,
    ) -> Result<usize, LoadError> {
        let count = self.u32()?;
        let needed = u64::from(count).saturating_mul(u64::from(min_entry));
        let left = u64::try_from(self.rest.len()).unwrap_or(u64::MAX);
        if needed > left {
            return Err(LoadError::CountExceedsFile { table });
        }
        Ok(count as usize)
    }

    /// Reads a string without checking or charging it, to measure ahead.
    pub(crate) fn skip_str(&mut self) -> Result<(), LoadError> {
        let len = self.u32()? as usize;
        self.take(len).map(|_| ())
    }

    /// Takes `bytes` from the budget, or fails with `LoadError::TooMuchMemory`.
    pub(crate) fn charge(&mut self, bytes: usize) -> Result<(), LoadError> {
        self.budget = u64::try_from(bytes)
            .ok()
            .and_then(|bytes| self.budget.checked_sub(bytes))
            .ok_or(LoadError::TooMuchMemory)?;
        Ok(())
    }

    /// An empty table with room for `len` entries, allocated without aborting.
    /// It is not charged: the caller charges what C allocates for it.
    pub(crate) fn reserve<T>(&self, len: usize) -> Result<Vec<T>, LoadError> {
        let mut table = Vec::new();
        table
            .try_reserve_exact(len)
            .map_err(|_| LoadError::TooMuchMemory)?;
        Ok(table)
    }

    /// A table of `len` entries that C allocates `entry_bytes` each for:
    /// charged first, then reserved.
    pub(crate) fn table<T>(&mut self, len: usize, entry_bytes: usize) -> Result<Vec<T>, LoadError> {
        self.charge(
            len.checked_mul(entry_bytes)
                .ok_or(LoadError::TooMuchMemory)?,
        )?;
        self.reserve(len)
    }
}
