use crate::LoadError;

/// A cursor over the file. Every read is bounds checked.
pub(crate) struct Reader<'a> {
    rest: &'a [u8],
}

impl<'a> Reader<'a> {
    pub(crate) fn new(bytes: &'a [u8]) -> Self {
        Self { rest: bytes }
    }

    pub(crate) fn rest(&self) -> &'a [u8] {
        self.rest
    }

    pub(crate) fn take(&mut self, n: usize) -> Result<&'a [u8], LoadError> {
        let (head, tail) = self.rest.split_at_checked(n).ok_or(LoadError::Truncated)?;
        self.rest = tail;
        Ok(head)
    }

    pub(crate) fn u32(&mut self) -> Result<u32, LoadError> {
        let bytes = self.take(4)?.try_into().map_err(|_| LoadError::Truncated)?;
        Ok(u32::from_le_bytes(bytes))
    }

    /// A `u32` byte length, then UTF-8 bytes.
    pub(crate) fn str(&mut self) -> Result<&'a str, LoadError> {
        let len = self.u32()? as usize;
        core::str::from_utf8(self.take(len)?).map_err(|_| LoadError::BadUtf8)
    }
}
