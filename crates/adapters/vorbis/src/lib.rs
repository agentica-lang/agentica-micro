//! Decodes OGG files with Vorbis, by `stb/stb_vorbis.c`. It is for the files
//! that come with an app: that C code had memory faults with files made to harm.

#![no_std]

extern crate alloc;

use alloc::borrow::Cow;
use alloc::vec::Vec;
use core::ffi::{c_char, c_int, c_uint};
use core::ptr::NonNull;

/// What `open` says of a file, as `STBVorbisError` has it.
const OUT_OF_MEMORY: c_int = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// The file is no OGG with Vorbis, or its start is damaged.
    NotVorbis,
    /// The file needs more than it may take, or there is no such memory.
    Memory,
}

/// A file and the place in it. The C code takes all its memory from `memory`.
pub struct Decoder<'a> {
    /// `None` is never seen: a file that opened once opens again.
    stream: Option<NonNull<Stream>>,
    data: Cow<'a, [u8]>,
    memory: Vec<u64>,
    rate: u32,
    channels: usize,
    frames: u64,
    memory_used: usize,
}

// SAFETY: the C code has no state outside of `stream`, and no thread of its own.
unsafe impl Send for Decoder<'_> {}

impl<'a> Decoder<'a> {
    /// `memory` is the most bytes that the decoder takes, apart from `data`. It
    /// takes them at once; `memory_used` says how many are enough.
    pub fn open(data: impl Into<Cow<'a, [u8]>>, memory: usize) -> Result<Self, Refused> {
        // By 8 bytes, for what the C code puts there.
        let mut room = Vec::new();
        room.try_reserve_exact(memory / size_of::<u64>())
            .map_err(|_| Refused::Memory)?;
        let mut decoder = Self {
            stream: None,
            data: data.into(),
            memory: room,
            rate: 0,
            channels: 0,
            frames: 0,
            memory_used: 0,
        };
        let stream = decoder.start()?;
        // SAFETY: `stream` is open, and nothing else uses it.
        let info = unsafe { stb_vorbis_get_info(stream.as_ptr()) };
        let working = info.setup_temp_memory.max(info.temp_memory);
        decoder.rate = info.sample_rate;
        decoder.channels = info.channels.unsigned_abs() as usize;
        decoder.memory_used = info.setup_memory as usize + working as usize;
        Ok(decoder)
    }

    fn start(&mut self) -> Result<NonNull<Stream>, Refused> {
        // What was there is overwritten.
        self.stream = None;
        let length = c_int::try_from(self.data.len()).map_err(|_| Refused::NotVorbis)?;
        let place = Place {
            start: self.memory.as_mut_ptr().cast(),
            bytes: c_int::try_from(self.memory.capacity() * size_of::<u64>())
                .map_err(|_| Refused::Memory)?,
        };
        let mut error = 0;
        // SAFETY: `data` has `length` bytes, and `memory` those of `place`, of
        // which the C code reads none before it writes it. It keeps pointers to
        // both: they stay where they are when `self` moves, and nobody else
        // writes them while there is a `stream`.
        let stream = unsafe {
            stb_vorbis_open_memory(self.data.as_ptr(), length, &mut error, &raw const place)
        };
        let Some(stream) = NonNull::new(stream) else {
            return Err(match error {
                OUT_OF_MEMORY => Refused::Memory,
                _ => Refused::NotVorbis,
            });
        };
        // SAFETY: `stream` is open, and nothing else uses it.
        let frames = unsafe { stb_vorbis_stream_length_in_samples64(stream.as_ptr()) };
        self.frames = frames.unsigned_abs();
        self.stream = Some(stream);
        Ok(stream)
    }

    /// The samples of a channel in a second.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    /// The samples of each channel in the whole file, as its last page says: a
    /// damaged file may have another number. 0 is not known.
    pub fn frames(&self) -> u64 {
        self.frames
    }

    /// As many bytes are enough for this file, apart from the file.
    pub fn memory_used(&self) -> usize {
        self.memory_used
    }

    /// Writes the next samples, those of all channels together, and gives how
    /// many of each channel: 0 is the end.
    pub fn read(&mut self, out: &mut [f32]) -> usize {
        let Some(stream) = self.stream else {
            return 0;
        };
        let room = c_int::try_from(out.len()).unwrap_or(c_int::MAX);
        // SAFETY: `stream` is open, only `self` has it, and the C code writes at
        // most `room` samples in `out`.
        let read = unsafe {
            stb_vorbis_get_samples_float_interleaved(
                stream.as_ptr(),
                self.channels as c_int,
                out.as_mut_ptr(),
                room,
            )
        };
        read.unsigned_abs() as usize
    }

    /// The next `read` is that of the start of the file. It opens the file again:
    /// `stb_vorbis_seek_start` leaves samples that were not read.
    pub fn rewind(&mut self) {
        let _ = self.start();
    }
}

impl core::fmt::Debug for Decoder<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Decoder")
            .field("rate", &self.rate)
            .field("channels", &self.channels)
            .field("frames", &self.frames)
            .finish_non_exhaustive()
    }
}

/// `stb_vorbis`.
#[repr(C)]
struct Stream {
    _private: [u8; 0],
}

/// `stb_vorbis_alloc`.
#[repr(C)]
struct Place {
    start: *mut c_char,
    bytes: c_int,
}

/// `stb_vorbis_info`.
#[repr(C)]
struct Info {
    sample_rate: c_uint,
    channels: c_int,
    setup_memory: c_uint,
    setup_temp_memory: c_uint,
    temp_memory: c_uint,
    max_frame_size: c_int,
}

// With a `Place` of its own a `Stream` has nothing to close.
unsafe extern "C" {
    fn stb_vorbis_open_memory(
        data: *const u8,
        length: c_int,
        error: *mut c_int,
        place: *const Place,
    ) -> *mut Stream;
    fn stb_vorbis_get_info(stream: *mut Stream) -> Info;
    fn stb_vorbis_stream_length_in_samples64(stream: *mut Stream) -> i64;
    fn stb_vorbis_get_samples_float_interleaved(
        stream: *mut Stream,
        channels: c_int,
        out: *mut f32,
        length: c_int,
    ) -> c_int;
}
