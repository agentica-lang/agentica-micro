use alloc::vec::Vec;

use crate::LoadError;

/// The largest file the loader reads (`AGC_MAX_FILE_BYTES` upstream).
pub const MAX_FILE_BYTES: usize = 256 * 1024 * 1024;

const BUDGET_FILE_FACTOR: u64 = 4;
const BUDGET_EXTRA: u64 = 1 << 20;

/// A cursor over the file with the memory budget of the load. Every read is
/// bounds checked, and every table the loader builds is charged first.
pub(crate) struct Reader<'a> {
    rest: &'a [u8],
    budget: u64,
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

    /// A `u32` byte length, then UTF-8 bytes.
    pub(crate) fn str(&mut self) -> Result<&'a str, LoadError> {
        let len = self.u32()? as usize;
        core::str::from_utf8(self.take(len)?).map_err(|_| LoadError::BadUtf8)
    }

    /// A `u32` byte length, then that many bytes of any content.
    pub(crate) fn bytes(&mut self) -> Result<&'a [u8], LoadError> {
        let len = self.u32()? as usize;
        self.take(len)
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

    /// An empty table with room for `len` entries, paid from the budget before
    /// the allocation and allocated without aborting.
    pub(crate) fn table<T>(&mut self, len: usize) -> Result<Vec<T>, LoadError> {
        self.budget = len
            .checked_mul(size_of::<T>())
            .and_then(|bytes| u64::try_from(bytes).ok())
            .and_then(|bytes| self.budget.checked_sub(bytes))
            .ok_or(LoadError::TooMuchMemory)?;
        let mut table = Vec::new();
        table
            .try_reserve_exact(len)
            .map_err(|_| LoadError::TooMuchMemory)?;
        Ok(table)
    }
}
