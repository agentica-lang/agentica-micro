//! The decoder with files whose sound is known, and with damaged ones.

use std::f64::consts::TAU;
use std::path::Path;

use micro_vorbis::{Decoder, Refused};

const MEMORY: usize = 1 << 20;

fn fixture(name: &str) -> Vec<u8> {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures");
    std::fs::read(fixtures.join(name)).expect(name)
}

/// What is left of the file, `part` samples of each channel at a time.
fn rest(decoder: &mut Decoder, part: usize) -> Vec<f32> {
    let channels = decoder.channels();
    let mut all = Vec::new();
    let mut samples = vec![0.0; part * channels];
    loop {
        match decoder.read(&mut samples) {
            0 => return all,
            read => all.extend_from_slice(&samples[..read * channels]),
        }
    }
}

/// How loud a tone of so many Hz is in a channel.
fn loudness(samples: &[f32], decoder: &Decoder, channel: usize, hertz: f64) -> f64 {
    let (mut sine, mut cosine, mut count) = (0.0, 0.0, 0.0);
    for frame in samples.chunks(decoder.channels()) {
        let turn = TAU * hertz * count / f64::from(decoder.rate());
        sine += f64::from(frame[channel]) * turn.sin();
        cosine += f64::from(frame[channel]) * turn.cos();
        count += 1.0;
    }
    2.0 * f64::hypot(sine, cosine) / count
}

#[test]
fn gives_the_sound_of_a_file_again_after_a_rewind() {
    let files: [(&str, u32, u64, &[f64]); 2] = [
        ("browser/assets/sounds/theme.ogg", 48_000, 96_000, &[300.0]),
        ("vorbis/two-tones.ogg", 44_100, 22_050, &[300.0, 700.0]),
    ];
    for (name, rate, frames, tones) in files {
        let data = fixture(name);
        let mut decoder = Decoder::open(&data, MEMORY).expect(name);
        assert_eq!(
            (decoder.rate(), decoder.channels(), decoder.frames()),
            (rate, tones.len(), frames),
            "{name}"
        );
        let all = rest(&mut decoder, 1000);
        assert_eq!(all.len() as u64, frames * tones.len() as u64, "{name}");
        for (channel, hertz) in tones.iter().enumerate() {
            let level = loudness(&all, &decoder, channel, *hertz);
            assert!((level - 0.5).abs() < 0.02, "{name}: {hertz} Hz at {level}");
            let other = loudness(&all, &decoder, channel, 1000.0 - hertz);
            assert!(other < 0.01, "{name}: the other channel at {other}");
        }
        decoder.rewind();
        decoder.read(&mut vec![0.0; 3001 * tones.len()]);
        decoder.rewind();
        assert!(rest(&mut decoder, 77) == all, "{name}");

        let needs = decoder.memory_used();
        println!("{name}: {needs} bytes of memory");
        let mut small = Decoder::open(data.clone(), needs).expect(name);
        assert!(rest(&mut small, 4096) == all, "{name}");
        assert_eq!(
            Decoder::open(&data, needs / 2).map(|_| ()),
            Err(Refused::Memory)
        );
    }
}

/// The C decoder leaves out more of its start than the format does.
#[test]
fn hears_a_file_that_starts_with_a_long_block_and_goes_on_with_short_ones() {
    let data = fixture("vorbis/long-then-short.ogg");
    let mut decoder = Decoder::open(&data, MEMORY).expect("a good file");
    let all = rest(&mut decoder, 4096);
    assert_eq!((decoder.frames(), all.len()), (12_032, 11_136));
    let level = loudness(&all, &decoder, 0, 300.0);
    assert!((level - 0.5).abs() < 0.05, "300 Hz at {level}");
}

#[test]
fn two_threads_open_files_at_a_time() {
    let data = fixture("vorbis/two-tones.ogg");
    let whole = ends(&data).expect("a good file");
    std::thread::scope(|scope| {
        for _ in 0..2 {
            scope.spawn(|| {
                for _ in 0..50 {
                    assert_eq!(ends(&data), Ok(whole));
                }
            });
        }
    });
}

/// Whatever comes, a file is refused or has an end, which is the same for any
/// size of the parts.
fn ends(data: &[u8]) -> Result<usize, Refused> {
    let mut decoder = Decoder::open(data, MEMORY)?;
    let all = rest(&mut decoder, 4096);
    decoder.rewind();
    let again = rest(&mut decoder, 333);
    // By their bits, as damage may give a NaN.
    let same = all.iter().map(|sample| sample.to_bits());
    assert!(
        same.eq(again.iter().map(|sample| sample.to_bits())),
        "{} and {} samples",
        all.len(),
        again.len()
    );
    Ok(all.len() / decoder.channels())
}

/// The last page of a file, with another place of its end and a right sum.
fn with_end(mut data: Vec<u8>, end: u64) -> Vec<u8> {
    let last = data.windows(4).rposition(|four| four == b"OggS");
    let page = &mut data[last.expect("a page")..];
    page[6..14].copy_from_slice(&end.to_le_bytes());
    page[22..26].fill(0);
    let mut sum = 0_u32;
    for byte in page.iter() {
        sum ^= u32::from(*byte) << 24;
        for _ in 0..8 {
            sum = (sum << 1) ^ if sum >> 31 == 1 { 0x04C1_1DB7 } else { 0 };
        }
    }
    page[22..26].copy_from_slice(&sum.to_le_bytes());
    data
}

#[test]
fn refuses_what_is_no_vorbis() {
    let whole = fixture("vorbis/two-tones.ogg");
    let mut opus = whole.clone();
    opus[28..36].copy_from_slice(b"OpusHead");
    let before_the_start = with_end(whole.clone(), 0xFFFF_FFFF_8000_0001);
    assert_eq!(ends(&with_end(whole.clone(), 22_050)), ends(&whole));
    let text = b"Nothing of a sound is in here, only words.";
    for (name, data) in [
        ("empty", &[][..]),
        ("text", text),
        ("zeros", &[0; 5000]),
        ("Opus", &opus),
        ("its end is before its start", &before_the_start),
        ("cut in its name", &whole[..30]),
        ("cut in its first page", &whole[..57]),
        ("cut in its setup", &whole[..1500]),
    ] {
        assert_eq!(ends(data), Err(Refused::NotVorbis), "{name}");
    }
    assert_eq!(
        Decoder::open(&whole, 0).map(|_| ()),
        Err(Refused::Memory),
        "no memory"
    );
    let mut decoder = Decoder::open(&whole, MEMORY).expect("a good file");
    assert_eq!(decoder.read(&mut [0.0]), 0, "no room for both channels");
    assert_eq!(decoder.read(&mut [0.0; 5]), 2, "whole samples");
}

#[test]
fn a_damaged_file_has_an_end() {
    let whole = fixture("vorbis/two-tones.ogg");
    let full = ends(&whole).expect("the whole file");
    // The start of the page in the middle of the sound: what follows is heard.
    let pages: Vec<usize> = (0..whole.len())
        .filter(|at| whole[*at..].starts_with(b"OggS"))
        .collect();
    let mut data = whole.clone();
    data[pages[3]] = b'x';
    let left = ends(&data).expect("its start is good");
    assert!(left > full / 2 && left < full, "{left} of {full}");

    // Of no known length: only its last block, which is then past its end, is lost.
    assert_eq!(ends(&with_end(whole.clone(), 0)), Ok(22_080 - 1024));

    let (mut refused, mut heard) = (0, 0);
    for length in (0..whole.len()).step_by(97) {
        match ends(&whole[..length]) {
            Ok(frames) => {
                assert!(frames <= full, "cut at {length}: {frames}");
                heard += 1;
            }
            Err(_) => refused += 1,
        }
    }
    for at in (0..whole.len()).step_by(7) {
        let mut data = whole.clone();
        data[at] ^= 1 << (at % 8);
        match ends(&data) {
            Ok(_) => heard += 1,
            Err(_) => refused += 1,
        }
    }
    assert!(refused > 0 && heard > 0, "{refused} refused, {heard} heard");
}
