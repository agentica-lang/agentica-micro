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

/// Whatever comes, a file is refused or has an end.
fn ends(data: &[u8]) -> Result<usize, Refused> {
    let mut decoder = Decoder::open(data, MEMORY)?;
    Ok(rest(&mut decoder, 4096).len() / decoder.channels())
}

#[test]
fn refuses_what_is_no_vorbis() {
    let whole = fixture("vorbis/two-tones.ogg");
    let mut opus = whole.clone();
    opus[28..36].copy_from_slice(b"OpusHead");
    let text = b"Nothing of a sound is in here, only words.";
    for (name, data) in [
        ("empty", &[][..]),
        ("text", text),
        ("zeros", &[0; 5000]),
        ("Opus", &opus),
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
}

#[test]
fn a_damaged_file_has_an_end() {
    let whole = fixture("vorbis/two-tones.ogg");
    let full = ends(&whole).expect("the whole file");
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
