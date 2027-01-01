//! Decodes OGG files with Vorbis, by `stb/stb_vorbis.c`. It is for the files
//! that come with an app: that C code had memory faults with files made to harm.

#![no_std]

extern crate alloc;

use alloc::borrow::Cow;
use alloc::vec::Vec;
use core::ffi::{c_char, c_int, c_uint};
use core::hint::spin_loop;
use core::ptr::NonNull;
use core::sync::atomic::{AtomicBool, Ordering};

/// The most samples of each channel that one call of the C code gives.
const AT_ONCE: usize = 4096;

/// The most parts of a page (`segments`) that may pass without a byte of it.
const PARTS: u32 = 255;

/// Whether a thread is in C code that uses its one global, the table of the
/// sums: each open writes it, and the search for the last page reads it. There is
/// no `Mutex` without `std`, and it spins for about a millisecond. It is not fair:
/// do not open, rewind or read a file of no known length all the time on two
/// threads, nor from a callback of the audio.
static TABLE: AtomicBool = AtomicBool::new(false);

struct Table;

impl Table {
    fn take() -> Self {
        while TABLE
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            spin_loop();
        }
        Self
    }
}

impl Drop for Table {
    fn drop(&mut self) {
        TABLE.store(false, Ordering::Release);
    }
}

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

// SAFETY: the C code has no thread of its own, and no state outside of `stream`
// but the table that `Table` guards.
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
        let _table = Table::take();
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
        self.frames = u64::try_from(frames).map_err(|_| Refused::NotVorbis)?;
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

    /// The samples of each channel in the whole file, as its last page says; 0 is
    /// not known. `read` may give fewer: of a damaged file, and of one that starts
    /// with a long block before short ones, whose start the C code leaves out.
    pub fn frames(&self) -> u64 {
        self.frames
    }

    /// As many bytes are most likely enough for this file, apart from the file:
    /// the C code does not count one small list that it needs for a moment.
    pub fn memory_used(&self) -> usize {
        self.memory_used
    }

    /// Writes the next samples, those of all channels together, and gives how
    /// many of each channel. It fills `out` but for the end of the file, and
    /// gives 0 there, or when `out` has no place for one sample of each channel.
    /// What is after them in `out` may have changed.
    pub fn read(&mut self, out: &mut [f32]) -> usize {
        let Some(stream) = self.stream else {
            return 0;
        };
        let wanted = out.len() / self.channels;
        let mut read = 0;
        let mut still = 0;
        // The C code also gives no sample where a block is damaged or only for the
        // start, and holds none then. Each call takes a byte of the file or a part
        // of the page, so it is over when neither is left.
        while read < wanted && still <= PARTS {
            let count = (wanted - read).min(AT_ONCE);
            let free = &mut out[read * self.channels..][..count * self.channels];
            // `frames` is 0 where each call of the C code looks for the last page.
            let _table = (self.frames == 0).then(Table::take);
            // SAFETY: `stream` is open, only `self` has it, and the C code writes
            // at most as many samples as `free` has.
            let (before, got, after) = unsafe {
                (
                    stb_vorbis_get_file_offset(stream.as_ptr()),
                    stb_vorbis_get_samples_float_interleaved(
                        stream.as_ptr(),
                        self.channels as c_int,
                        free.as_mut_ptr(),
                        free.len() as c_int,
                    ),
                    stb_vorbis_get_file_offset(stream.as_ptr()),
                )
            };
            let got = usize::try_from(got).unwrap_or(0).min(count);
            read += got;
            still = if got > 0 || after != before {
                0
            } else {
                still + 1
            };
        }
        read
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
    fn stb_vorbis_get_file_offset(stream: *mut Stream) -> c_uint;
    fn stb_vorbis_get_samples_float_interleaved(
        stream: *mut Stream,
        channels: c_int,
        out: *mut f32,
        length: c_int,
    ) -> c_int;
}
