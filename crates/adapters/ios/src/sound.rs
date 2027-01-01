//! The files of `Sound`, from the folder `assets` of the app, as samples. An OGG
//! is decoded here, and a WAV or an MP3 by iOS (`app/sound.m`), which also plays
//! them.

use std::fs;
use std::path::{Path, PathBuf};

use micro_hosted::sound::{MAX_BYTES, MAX_MS, MAX_MUSIC};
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
    fn rewind(&mut self);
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

    fn rewind(&mut self) {
        Decoder::rewind(self);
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
        let data = fs::read(file).map_err(refusal)?;
        let (mut start, mut end) = (0, u64::MAX);
        let reader: Box<dyn Reader> = if data.starts_with(b"OggS") {
            Box::new(
                Decoder::open(data, MEMORY).map_err(|refused| match refused {
                    Refused::NotVorbis => NOT_SOUND,
                    Refused::Memory => FAILED,
                })?,
            )
        } else {
            if let Some(sound) = mp3_sound(&data) {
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
            self.reader.rewind();
            self.place = 0;
        }
        filled
    }
}

/// Where the sound of an MP3 starts and ends, when its encoder wrote it in the
/// first frame, after `Xing` or `Info`, as LAME does. iOS already takes away the
/// 529 samples that each decoder puts before it.
fn mp3_sound(data: &[u8]) -> Option<(u64, u64)> {
    let word = |at: usize| Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?));
    let first = match data.get(..10)? {
        [b'I', b'D', b'3', _, _, _, a, b, c, d] => {
            10 + [a, b, c, d]
                .iter()
                .fold(0, |size, part| size << 7 | usize::from(**part & 0x7F))
        }
        _ => 0,
    };
    let header = word(first)?;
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
    let tag = first + 4 + side;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::tests::kept;

    /// A sound of iOS: each sample of a channel is its number.
    struct Numbers {
        channels: usize,
        frames: usize,
        place: usize,
    }

    impl Reader for Numbers {
        fn shape(&self) -> Shape {
            Shape {
                rate: 48_000.0,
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

        fn rewind(&mut self) {
            self.place = 0;
        }
    }

    /// By its name, as what iOS decodes is not here.
    fn open(file: &Path) -> Option<Box<dyn Reader>> {
        let (channels, frames) = match file.file_name()?.to_str()? {
            // What iOS gives of it: its 85 blocks.
            "theme.mp3" => (1, 85 * 1152),
            "ten seconds" => (2, 480_000),
            "longer" => (1, 480_048),
            "empty" => (2, 0),
            "surround" => (6, 1000),
            _ => return None,
        };
        Some(Box::new(Numbers {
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
    fn a_clip_is_whole_or_refused() {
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
        for (name, data) in [
            ("ten seconds", &b"RIFF"[..]),
            ("longer", b"RIFF"),
            ("empty", b"RIFF"),
            ("surround", b"RIFF"),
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
        for name in ["empty", "surround", "words", "cut.ogg", "limit"] {
            assert_eq!(size(name), Err(NOT_SOUND), "{name}");
        }
        assert!(made.music("over").is_ok());
        assert_eq!(made.music("music").err(), Some(TOO_BIG));
        assert_eq!(made.music("none").err(), Some(NO_ASSET));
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
        let mut nothing = Track {
            reader: open(Path::new("empty")).unwrap(),
            channels: 2,
            start: 0,
            end: u64::MAX,
            place: 0,
        };
        assert_eq!(nothing.fill(&mut [0.0; 8], true), 0);
    }
}
