/// Writes `.agcb` bytes by hand, independently of the decoder, so a test can
/// build a file and read it back through the real reader.
#[derive(Default)]
pub struct Writer {
    bytes: Vec<u8>,
}

impl Writer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn raw(mut self, bytes: &[u8]) -> Self {
        self.bytes.extend_from_slice(bytes);
        self
    }

    pub fn u32(self, value: u32) -> Self {
        self.raw(&value.to_le_bytes())
    }

    pub fn str(self, text: &str) -> Self {
        let len = u32::try_from(text.len()).expect("string fits a u32");
        self.u32(len).raw(text.as_bytes())
    }

    pub fn header(self, format_version: u32, agentica_version: &str) -> Self {
        self.raw(b"AGCB").u32(format_version).str(agentica_version)
    }

    pub fn finish(self) -> Vec<u8> {
        self.bytes
    }
}
