//! The files of `Sound`, from the folder `assets` of the app, as samples. An OGG
//! is decoded here, and a WAV or an MP3 by iOS, behind `Open`.

use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::Duration;

use micro_hosted::sound::{MAX_BYTES, MAX_CLIPS, MAX_MS, MAX_MUSIC};
use micro_vorbis::{Decoder, Refused};

use crate::store::refusal;

// The refusals of `Ops`.
const NO_ASSET: i32 = -1;
const TOO_BIG: i32 = -2;
const FAILED: i32 = -3;
const TOO_LONG: i32 = -4;
pub const NOT_SOUND: i32 = -5;

/// The most memory for the decoder of an OGG. Stereo files of the usual encoder
/// take up to 223 KB.
const MEMORY: usize = 1 << 20;

/// The bytes of the first frame of an MP3 that may have what LAME writes.
const MP3_TAG: u64 = 256;

/// The samples of each channel that are read at a time.
const PART: usize = 4096;

pub struct Shape {
    pub rate: f64,
    pub channels: usize,
}

impl Shape {
    /// What `AVAudioEngine` surely takes.
    fn plays(&self) -> bool {
        (1..=2).contains(&self.channels) && (4_000.0..=192_000.0).contains(&self.rate)
    }
}

/// A file that is open, at some place. A frame is a sample of each channel.
pub trait Reader: Send {
    fn shape(&self) -> Shape;
    /// The next frames, and how many: 0 is the end. `out` holds whole ones.
    fn read(&mut self, out: &mut [f32]) -> usize;
    /// To its start, or the track is over.
    fn rewind(&mut self) -> bool;
}

impl Reader for Decoder<'static> {
    fn shape(&self) -> Shape {
        Shape {
            rate: self.rate().into(),
            channels: self.channels(),
        }
    }

    fn read(&mut self, out: &mut [f32]) -> usize {
        Decoder::read(self, out)
    }

    fn rewind(&mut self) -> bool {
        Decoder::rewind(self);
        true
    }
}

/// How iOS opens a file, or `None` when it is no sound.
pub type Open = fn(&Path) -> Option<Box<dyn Reader>>;

/// A sound without the silence that its encoder wrote down.
pub struct Track {
    reader: Box<dyn Reader>,
    channels: usize,
    start: u64,
    end: u64,
    place: u64,
}

impl Track {
    pub fn open(file: &Path, open: Open) -> Result<(Self, Shape), i32> {
        let mut bytes = File::open(file).map_err(refusal)?;
        let mut data = part(&mut bytes, 0, 10).map_err(refusal)?;
        let (mut start, mut end) = (0, u64::MAX);
        let reader: Box<dyn Reader> = if data.starts_with(b"OggS") {
            bytes.read_to_end(&mut data).map_err(refusal)?;
            Box::new(Decoder::open(data, MEMORY).map_err(undecoded)?)
        } else {
            let first = part(&mut bytes, first_frame(&data), MP3_TAG).map_err(refusal)?;
            if let Some(sound) = mp3_sound(&first) {
                (start, end) = sound;
            }
            open(file).ok_or(NOT_SOUND)?
        };
        let shape = reader.shape();
        if !shape.plays() {
            return Err(NOT_SOUND);
        }
        let track = Self {
            reader,
            channels: shape.channels,
            start,
            end,
            place: 0,
        };
        Ok((track, shape))
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    fn read(&mut self, out: &mut [f32]) -> usize {
        loop {
            let early = self.place < self.start;
            let left = if early { self.start } else { self.end } - self.place;
            let count = left.min((out.len() / self.channels) as u64) as usize;
            if count == 0 {
                return 0;
            }
            let read = self.reader.read(&mut out[..count * self.channels]);
            self.place += read as u64;
            if read == 0 || !early {
                return read;
            }
        }
    }

    /// Fills `out` but for the end of a track that does not repeat, and gives how
    /// many frames.
    pub fn fill(&mut self, out: &mut [f32], repeat: bool) -> usize {
        let wanted = out.len() / self.channels;
        let mut filled = 0;
        let mut silent = false;
        while filled < wanted {
            let read = self.read(&mut out[filled * self.channels..]);
            filled += read;
            if read > 0 {
                silent = false;
                continue;
            }
            // One with nothing in it would start over for ever.
            if !repeat || silent {
                break;
            }
            silent = true;
            if !self.reader.rewind() {
                break;
            }
            self.place = 0;
        }
        filled
    }
}

fn undecoded(refused: Refused) -> i32 {
    match refused {
        Refused::NotVorbis => NOT_SOUND,
        Refused::Memory => FAILED,
    }
}

fn part(file: &mut File, from: u64, length: u64) -> io::Result<Vec<u8>> {
    file.seek(SeekFrom::Start(from))?;
    let mut data = Vec::new();
    file.take(length).read_to_end(&mut data)?;
    Ok(data)
}

/// Where the first frame of an MP3 is, by the start of the file.
fn first_frame(data: &[u8]) -> u64 {
    match data {
        [b'I', b'D', b'3', _, _, _, size @ ..] => size
            .iter()
            .fold(0, |size, part| size << 7 | u64::from(part & 0x7F))
            .saturating_add(10),
        _ => 0,
    }
}

/// Where the sound of an MP3 starts and ends, when its encoder wrote it in the
/// first frame, after `Xing` or `Info`, as LAME does. iOS already takes away the
/// 529 samples that each decoder puts before it.
fn mp3_sound(data: &[u8]) -> Option<(u64, u64)> {
    let word = |at: usize| Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?));
    let header = word(0)?;
    if header >> 21 != 0x7FF {
        return None;
    }
    let (newest, mono) = (header >> 19 & 3 == 3, header >> 6 & 3 == 3);
    let (side, samples) = match (newest, mono) {
        (true, false) => (32, 1152),
        (true, true) => (17, 1152),
        (false, false) => (17, 576),
        (false, true) => (9, 576),
    };
    let tag = 4 + side;
    let (name, flags) = (data.get(tag..tag + 4)?, word(tag + 4)?);
    if !matches!(name, b"Xing" | b"Info") || flags & 1 == 0 {
        return None;
    }
    let frames = u64::from(word(tag + 8)?) * samples;
    let sizes = [(1, 4), (2, 4), (4, 100), (8, 4)];
    let encoder = tag
        + 8
        + sizes
            .iter()
            .filter(|(bit, _)| flags & bit != 0)
            .map(|(_, size)| size)
            .sum::<usize>();
    if *data.get(encoder)? == 0 {
        return None;
    }
    let silence = u64::from(word(encoder + 21)? >> 8);
    let (before, after) = (silence >> 12, silence & 0xFFF);
    let length = frames
        .checked_sub(before + after)
        .filter(|length| *length > 0)?;
    Some((before, before + length))
}

/// A whole sound, its channels together.
pub struct Clip {
    pub samples: Vec<f32>,
    pub shape: Shape,
}

pub struct Sounds {
    pub folder: PathBuf,
    pub open: Open,
}

impl Sounds {
    fn find(&self, name: &str, most: usize) -> Result<PathBuf, i32> {
        let file = self.folder.join(name);
        let about = fs::metadata(&file).map_err(refusal)?;
        if about.is_dir() {
            return Err(NO_ASSET);
        }
        if about.len() > most as u64 {
            return Err(TOO_BIG);
        }
        Ok(file)
    }

    /// Past a limit it is refused, never shortened. A file that is cut in its sound
    /// is a shorter clip.
    pub fn clip(&self, name: &str) -> Result<Clip, i32> {
        let (mut track, shape) = Track::open(&self.find(name, MAX_BYTES)?, self.open)?;
        let mut samples = Vec::new();
        loop {
            let old = samples.len();
            samples.resize(old + PART * shape.channels, 0.0);
            let read = track.fill(&mut samples[old..], false);
            samples.truncate(old + read * shape.channels);
            let ms = (samples.len() / shape.channels) as f64 * 1000.0 / shape.rate;
            if ms as i64 > MAX_MS {
                return Err(TOO_LONG);
            }
            if read == 0 {
                break;
            }
        }
        if samples.is_empty() {
            return Err(NOT_SOUND);
        }
        Ok(Clip { samples, shape })
    }

    /// The file of a track: it is opened when it starts.
    pub fn music(&self, name: &str) -> Result<PathBuf, i32> {
        self.find(name, MAX_MUSIC)
    }
}

/// The clips that the queue of the sounds did not take yet. A program that loads
/// and drops them faster than it does waits for it, or they would fill the memory.
#[derive(Default)]
pub struct Untaken {
    count: Mutex<usize>,
    fewer: Condvar,
}

impl Untaken {
    /// One more, which waits while there are as many as a program may have. After
    /// `limit` it goes on all the same, and gives `false`.
    pub fn add(&self, limit: Duration) -> bool {
        let count = self.count.lock().unwrap_or_else(PoisonError::into_inner);
        let (mut count, _) = self
            .fewer
            .wait_timeout_while(count, limit, |count| *count >= MAX_CLIPS)
            .unwrap_or_else(PoisonError::into_inner);
        let fits = *count < MAX_CLIPS;
        *count += 1;
        fits
    }

    pub fn take(&self) {
        let mut count = self.count.lock().unwrap_or_else(PoisonError::into_inner);
        *count = count.saturating_sub(1);
        self.fewer.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::tests::kept;

    /// A sound of iOS: each sample of a channel is its number.
    struct Numbers {
        rate: f64,
        channels: usize,
        frames: usize,
        place: usize,
    }

    impl Reader for Numbers {
        fn shape(&self) -> Shape {
            Shape {
                rate: self.rate,
                channels: self.channels,
            }
        }

        /// It gives less than it is asked for, as iOS may.
        fn read(&mut self, out: &mut [f32]) -> usize {
            let count = (out.len() / self.channels)
                .min(self.frames - self.place)
                .min(1000);
            for (at, sample) in out[..count * self.channels].iter_mut().enumerate() {
                *sample = (self.place + at / self.channels) as f32;
            }
            self.place += count;
            count
        }

        /// iOS fails to, for two channels.
        fn rewind(&mut self) -> bool {
            self.place = 0;
            self.channels == 1
        }
    }

    /// By its name, as what iOS decodes is not here.
    fn open(file: &Path) -> Option<Box<dyn Reader>> {
        let (rate, channels, frames) = match file.file_name()?.to_str()? {
            // What iOS gives of it: its 85 blocks.
            "theme.mp3" => (48_000.0, 1, 85 * 1152),
            "ten seconds" => (48_000.0, 2, 480_000),
            "longer" => (48_000.0, 1, 480_048),
            "empty" => (48_000.0, 2, 0),
            "nothing" => (48_000.0, 1, 0),
            "surround" => (48_000.0, 6, 1000),
            "no channel" => (48_000.0, 0, 1000),
            "no rate" => (0.0, 1, 1000),
            "too slow" => (3_999.0, 1, 1000),
            "slowest" => (4_000.0, 1, 1000),
            "fastest" => (192_000.0, 2, 1000),
            "too fast" => (192_001.0, 1, 1000),
            _ => return None,
        };
        Some(Box::new(Numbers {
            rate,
            channels,
            frames,
            place: 0,
        }))
    }

    fn sounds(folder: &str) -> Sounds {
        Sounds {
            folder: Path::new("../../../fixtures").join(folder),
            open,
        }
    }

    #[test]
    fn a_clip_is_refused_past_a_limit() {
        let found = sounds("browser/assets/sounds");
        for (name, frames) in [("theme.ogg", 96_000), ("theme.mp3", 96_000)] {
            let clip = found
                .clip(name)
                .unwrap_or_else(|code| panic!("{name}: {code}"));
            assert_eq!(
                (clip.shape.channels, clip.samples.len()),
                (1, frames),
                "{name}"
            );
        }
        assert_eq!(found.clip("none.ogg").err(), Some(NO_ASSET));
        assert_eq!(
            sounds("browser/assets").clip("sounds").err(),
            Some(NO_ASSET)
        );

        let made = kept("sounds");
        fs::create_dir_all(&made.folder).unwrap();
        let stereo = fs::read("../../../fixtures/vorbis/two-tones.ogg").unwrap();
        let theme = fs::read(found.folder.join("theme.ogg")).unwrap();
        for (name, data) in [
            ("ten seconds", &b"RIFF"[..]),
            ("longer", b"RIFF"),
            ("empty", b"RIFF"),
            ("surround", b"RIFF"),
            ("no channel", b"RIFF"),
            ("no rate", b"RIFF"),
            ("too slow", b"RIFF"),
            ("slowest", b"RIFF"),
            ("fastest", b"RIFF"),
            ("too fast", b"RIFF"),
            ("shorter.ogg", &theme[..theme.len() / 4 * 3]),
            ("words", b"no sound"),
            ("cut.ogg", &stereo[..2000]),
            ("limit", &vec![0; MAX_BYTES]),
            ("over", &vec![0; MAX_BYTES + 1]),
            ("music", &vec![0; MAX_MUSIC + 1]),
        ] {
            fs::write(made.folder.join(name), data).unwrap();
        }
        let made = Sounds {
            folder: made.folder.clone(),
            open,
        };
        let size = |name| made.clip(name).map(|clip| clip.samples.len());
        assert_eq!(size("ten seconds"), Ok(960_000));
        assert_eq!(size("longer"), Err(TOO_LONG));
        assert_eq!(size("over"), Err(TOO_BIG));
        assert_eq!(size("slowest"), Ok(1000));
        assert_eq!(size("fastest"), Ok(2000));
        for name in [
            "empty",
            "surround",
            "no channel",
            "no rate",
            "too slow",
            "too fast",
            "words",
            "cut.ogg",
            "limit",
        ] {
            assert_eq!(size(name), Err(NOT_SOUND), "{name}");
        }
        let shorter = size("shorter.ogg").unwrap();
        assert!(shorter > 0 && shorter < 96_000, "{shorter}");
        assert_eq!(undecoded(Refused::Memory), FAILED);
        assert!(made.music("over").is_ok());
        assert_eq!(made.music("music").err(), Some(TOO_BIG));
        assert_eq!(made.music("none").err(), Some(NO_ASSET));
    }

    #[test]
    fn the_sound_of_an_mp3_is_what_its_encoder_wrote() {
        const MPEG1: [u8; 4] = [0xFF, 0xFB, 0x90, 0x00];
        const MPEG2_MONO: [u8; 4] = [0xFF, 0xF3, 0x90, 0xC0];
        // Ten frames, silence of 576 samples before the sound and 1000 after it.
        let first = |header: [u8; 4], side: usize, flags: u8, encoder: &[u8]| {
            let sizes = [(1, 4), (2, 4), (4, 100), (8, 4)];
            let rest = sizes.iter().filter(|(bit, _)| flags & bit != 0);
            let mut data = header.to_vec();
            data.resize(4 + side, 0);
            data.extend(b"Xing\0\0\0");
            data.push(flags);
            data.extend([0, 0, 0, 10]);
            data.resize(
                data.len() + rest.map(|(_, size)| size).sum::<usize>() - 4,
                0,
            );
            data.extend(encoder);
            data.resize(data.len() + 21 - encoder.len(), 0);
            data.extend([0x24, 0x03, 0xE8, 0]);
            data
        };
        let stereo = first(MPEG1, 32, 15, b"LAME3.100");
        let mut no_tag = stereo.clone();
        no_tag[36..40].fill(0);
        let cut = stereo[..stereo.len() - 2].to_vec();
        for (name, data, sound) in [
            ("stereo", stereo, Some((576, 10_520))),
            (
                "MPEG-2, mono",
                first(MPEG2_MONO, 9, 15, b"LAME3.100"),
                Some((576, 4_760)),
            ),
            (
                "only the frames",
                first(MPEG1, 32, 1, b"Lavf"),
                Some((576, 10_520)),
            ),
            ("no encoder", first(MPEG1, 32, 15, b"\0"), None),
            ("no tag", no_tag, None),
            ("cut", cut, None),
        ] {
            assert_eq!(mp3_sound(&data), sound, "{name}");
        }
        assert_eq!(first_frame(b"ID3\x04\0\0\0\0\x02\x01"), 10 + 257);
        assert_eq!(first_frame(&MPEG1), 0);

        // The frame is found after an ID3 that is longer than what is read.
        let made = kept("tagged");
        fs::create_dir_all(&made.folder).unwrap();
        let mut file = b"ID3\x04\0\0\0\0\x08\0".to_vec();
        file.resize(10 + 1024, 0);
        file.extend(first(MPEG1, 32, 15, b"LAME3.100"));
        let file_name = made.folder.join("theme.mp3");
        fs::write(&file_name, file).unwrap();
        let (track, _) = Track::open(&file_name, open).ok().unwrap();
        assert_eq!((track.start, track.end), (576, 10_520));
    }

    #[test]
    fn a_load_waits_only_for_a_queue_that_is_behind() {
        let long = Duration::from_secs(600);
        let untaken = Untaken::default();
        for _ in 0..MAX_CLIPS {
            assert!(untaken.add(long));
        }
        // The queue never runs.
        assert!(!untaken.add(Duration::ZERO));
        // It has to take two before one more fits.
        std::thread::scope(|scope| {
            let load = scope.spawn(|| untaken.add(long));
            untaken.take();
            untaken.take();
            assert!(load.join().unwrap());
        });
        assert!(!untaken.add(Duration::ZERO));
        for _ in 0..2 * MAX_CLIPS {
            untaken.take();
        }
        assert!(untaken.add(Duration::ZERO));
    }

    /// The parts are not those of the file.
    #[test]
    fn a_track_repeats_with_nothing_between() {
        let folder = sounds("browser/assets/sounds").folder;
        for name in ["theme.ogg", "theme.mp3"] {
            let file = folder.join(name);
            let fill = |frames: usize, repeat| {
                let mut track = Track::open(&file, open)
                    .unwrap_or_else(|code| panic!("{name}: {code}"))
                    .0;
                let mut all = Vec::new();
                while all.len() < frames {
                    let mut part = [0.0; 12_000];
                    let filled = track.fill(&mut part, repeat);
                    all.extend_from_slice(&part[..filled]);
                    if filled < part.len() {
                        break;
                    }
                }
                all
            };
            let once = fill(usize::MAX, false);
            assert_eq!(once.len(), 96_000, "{name}");
            let more = fill(252_000, true);
            assert!(
                more[..96_000] == once && more[96_000..192_000] == once,
                "{name}"
            );
            assert!(more[192_000..] == once[..60_000], "{name}");
            if name == "theme.mp3" {
                assert_eq!((once[0], once[95_999]), (576.0, 96_575.0));
            }
        }
        let mut broken = Track {
            reader: open(Path::new("fastest")).unwrap(),
            channels: 2,
            start: 0,
            end: u64::MAX,
            place: 0,
        };
        assert_eq!(broken.fill(&mut [0.0; 4000], true), 1000);
        let mut nothing = Track {
            reader: open(Path::new("nothing")).unwrap(),
            channels: 1,
            start: 0,
            end: u64::MAX,
            place: 0,
        };
        assert_eq!(nothing.fill(&mut [0.0; 8], true), 0);
    }
}
