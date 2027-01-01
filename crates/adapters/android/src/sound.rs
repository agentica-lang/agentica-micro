//! The tests of `Sound` (`micro_hosted::sound`) as the app has it, over the
//! bridge that `Sound.java` answers.

mod tests {
    use std::sync::Mutex;

    use micro_hosted::asset::{BAD_NAME, BAD_PATH, MAX_NAME};
    use micro_hosted::sound::{
        ARGUMENTS, BAD_RATE, BAD_VOLUME, Call, FAILED, MAX_BYTES, MAX_CLIPS, MAX_MS, MAX_STREAMS,
        MUSIC_TOO_BIG, NO_SOUND, NO_STREAM, NOT_SOUND, NOT_THERE, Ops, Player, Sound, TOO_BIG,
        TOO_LONG, TOO_MANY_CLIPS, without_sound,
    };
    use micro_ports::{HostCall, HostType, HostValue};

    use crate::surface::{Surface, Taken};

    #[derive(Clone, Debug, PartialEq)]
    enum Music {
        Play(String, f32, bool),
        Volume(f32),
        Pause(bool),
        Stop,
    }

    type Recorded = (Vec<(i32, u32, u32)>, Vec<i32>, Vec<i32>, bool);

    /// The bridge in memory: the assets of the fixture, and a record
    /// of every play, stop, unload and release.
    struct Fake {
        state: Mutex<FakeState>,
        /// Whether `stop_music` panics.
        panics: bool,
    }

    #[derive(Default)]
    struct FakeState {
        next_sound: i32,
        next_stream: i32,
        plays: Vec<(i32, u32, u32)>,
        stops: Vec<i32>,
        unloads: Vec<i32>,
        music: Vec<Music>,
        released: bool,
    }

    impl Fake {
        fn new() -> Self {
            Self {
                state: Mutex::new(FakeState::default()),
                panics: false,
            }
        }

        fn music(&self) -> Vec<Music> {
            self.state.lock().unwrap().music.clone()
        }

        fn note(&self, music: Music) {
            self.state.lock().unwrap().music.push(music);
        }

        fn snapshot(&self) -> Recorded {
            let state = self.state.lock().unwrap();
            (
                state.plays.clone(),
                state.stops.clone(),
                state.unloads.clone(),
                state.released,
            )
        }
    }

    impl Player for Fake {
        fn play(&self, sound_id: i32, volume: f32, rate: f32) -> i32 {
            let mut state = self.state.lock().unwrap();
            state
                .plays
                .push((sound_id, volume.to_bits(), rate.to_bits()));
            // The silent clip's plays never start, as with a pool
            // that has no free stream.
            if sound_id == 900 {
                return 0;
            }
            state.next_stream += 1;
            state.next_stream
        }

        fn stop(&self, stream_id: i32) {
            self.state.lock().unwrap().stops.push(stream_id);
        }

        fn unload(&self, sound_id: i32) {
            self.state.lock().unwrap().unloads.push(sound_id);
        }

        fn music_volume(&self, volume: f32) {
            self.note(Music::Volume(volume));
        }

        fn pause_music(&self, paused: bool) {
            self.note(Music::Pause(paused));
        }

        fn stop_music(&self) {
            self.note(Music::Stop);
            assert!(!self.panics, "the bridge panics");
        }

        fn release(&self) {
            self.state.lock().unwrap().released = true;
        }
    }

    impl Ops for Fake {
        fn load(&self, name: &str) -> i32 {
            let mut state = self.state.lock().unwrap();
            match name {
                "silent.wav" => 900,
                "beep.wav" => {
                    state.next_sound += 1;
                    state.next_sound
                }
                "big.wav" => -2,
                "long.wav" => -4,
                "bad.wav" => -5,
                _ => -1,
            }
        }

        fn play_music(&self, name: &str, volume: f32, repeat: bool) -> i32 {
            match name {
                "theme.ogg" => {
                    self.note(Music::Play(name.into(), volume, repeat));
                    0
                }
                "big.ogg" => -2,
                "broken.ogg" => -3,
                _ => -1,
            }
        }
    }

    fn clip(id: u64) -> HostValue {
        HostValue::Resource(id)
    }

    fn play_args(id: u64, volume: f64, rate: f64) -> Vec<HostValue> {
        vec![clip(id), HostValue::Float(volume), HostValue::Float(rate)]
    }

    /// Runs `body` with the registry over `fake`, a caller by key,
    /// and the `Sound` itself for the drops a registry call cannot see.
    fn offered(body: impl FnOnce(&Sound<'_>, &Fake, &dyn Fn(&str, Vec<HostValue>) -> Call)) {
        let fake = Fake::new();
        let sound = Sound::new(&fake);
        sound.with_functions(|registry| {
            let call = |key: &str, args: Vec<HostValue>| {
                let function = registry
                    .functions()
                    .iter()
                    .find(|function| function.key == key)
                    .unwrap();
                (function.call)(args)
            };
            body(&sound, &fake, &call);
        });
    }

    #[test]
    fn the_caps_are_the_ones_sound_agc_names() {
        assert_eq!(
            (MAX_NAME, MAX_BYTES, MAX_MS, MAX_CLIPS, MAX_STREAMS),
            (256, 1024 * 1024, 10_000, 16, 8)
        );
    }

    #[test]
    fn loads_plays_and_stops() {
        offered(|sound, fake, call| {
            let loaded = call("Sound.load", vec![HostValue::String("beep.wav".into())]);
            assert_eq!(loaded, Ok(HostCall::Done(clip(0))));
            // Two plays of the one clip sound together.
            assert_eq!(
                call("Sound.play", play_args(0, 0.5, 1.0)),
                Ok(HostCall::Done(HostValue::Int(1)))
            );
            assert_eq!(
                call("Sound.play", play_args(0, 1.0, 2.0)),
                Ok(HostCall::Done(HostValue::Int(2)))
            );
            assert_eq!(
                call("Sound.stop", vec![HostValue::Int(1)]),
                Ok(HostCall::Done(HostValue::Void))
            );
            let (plays, stops, unloads, released) = fake.snapshot();
            assert_eq!(
                plays,
                [
                    (1, 0.5_f32.to_bits(), 1.0_f32.to_bits()),
                    (1, 1.0_f32.to_bits(), 2.0_f32.to_bits()),
                ]
            );
            assert_eq!(stops, [1]);
            assert_eq!(unloads, Vec::<i32>::new());
            assert!(!released);
            // Dropping the clip stops its other play and unloads it.
            sound.release(0);
            let (_, stops, unloads, _) = fake.snapshot();
            assert_eq!(stops, [1, 2]);
            assert_eq!(unloads, [1]);
            assert_eq!(call("Sound.play", play_args(0, 0.5, 1.0)), Err(ARGUMENTS));
        });
    }

    #[test]
    fn refusals_load_and_play_nothing() {
        offered(|_, fake, call| {
            for (name, want) in [
                ("missing.wav", NOT_THERE),
                ("big.wav", TOO_BIG),
                ("long.wav", TOO_LONG),
                ("bad.wav", NOT_SOUND),
            ] {
                assert_eq!(
                    call("Sound.load", vec![HostValue::String(name.into())]),
                    Err(want),
                    "{name:?}"
                );
            }
            for name in [
                ".",
                "./a.wav",
                "a/./b.wav",
                "../up.wav",
                "/rooted.wav",
                "a//b.wav",
                "a\\b.wav",
                "trailing/",
            ] {
                assert_eq!(
                    call("Sound.load", vec![HostValue::String(name.into())]),
                    Err(BAD_PATH),
                    "{name:?}"
                );
            }
            assert_eq!(
                call("Sound.load", vec![HostValue::String(String::new())]),
                Err(BAD_NAME)
            );
            assert_eq!(
                call(
                    "Sound.load",
                    vec![HostValue::String("n".repeat(MAX_NAME + 1))]
                ),
                Err(BAD_NAME)
            );
            assert_eq!(call("Sound.load", vec![]), Err(ARGUMENTS));
            // The silent clip loads, but its play never starts.
            assert_eq!(
                call("Sound.load", vec![HostValue::String("silent.wav".into())]),
                Ok(HostCall::Done(clip(0)))
            );
            assert_eq!(call("Sound.play", play_args(0, 0.5, 1.0)), Err(NO_STREAM));
            assert_eq!(call("Sound.play", play_args(9, 0.5, 1.0)), Err(ARGUMENTS));
            for volume in [-0.5, 1.5, f64::NAN] {
                assert_eq!(
                    call("Sound.play", play_args(0, volume, 1.0)),
                    Err(BAD_VOLUME),
                    "{volume:?}"
                );
            }
            for rate in [0.25, 2.5, f64::NAN] {
                assert_eq!(
                    call("Sound.play", play_args(0, 0.5, rate)),
                    Err(BAD_RATE),
                    "{rate:?}"
                );
            }
            assert_eq!(call("Sound.stop", vec![HostValue::Int(0)]), Err(ARGUMENTS));
            assert_eq!(call("Sound.stop", vec![HostValue::Int(-1)]), Err(ARGUMENTS));
            let (plays, stops, unloads, _) = fake.snapshot();
            assert_eq!(plays.len(), 1);
            assert_eq!(stops, Vec::<i32>::new());
            assert_eq!(unloads, Vec::<i32>::new());
        });
    }

    #[test]
    fn the_sixteenth_clip_loads_and_the_seventeenth_does_not() {
        offered(|_, _, call| {
            for want in 0..MAX_CLIPS as u64 {
                assert_eq!(
                    call("Sound.load", vec![HostValue::String("beep.wav".into())]),
                    Ok(HostCall::Done(clip(want)))
                );
            }
            assert_eq!(
                call("Sound.load", vec![HostValue::String("beep.wav".into())]),
                Err(TOO_MANY_CLIPS)
            );
        });
    }

    #[test]
    fn only_the_newest_streams_are_tracked() {
        offered(|sound, fake, call| {
            assert_eq!(
                call("Sound.load", vec![HostValue::String("beep.wav".into())]),
                Ok(HostCall::Done(clip(0)))
            );
            // Twelve plays of the one clip, none stopped: the
            // tracked set stays at the pool's eight newest streams.
            for stream in 1..=12_i64 {
                assert_eq!(
                    call("Sound.play", play_args(0, 0.5, 1.0)),
                    Ok(HostCall::Done(HostValue::Int(stream)))
                );
            }
            // Each play past the cap stopped the oldest tracked
            // stream (1 to 4) to make room.
            let (_, stops, _, _) = fake.snapshot();
            assert_eq!(stops, [1, 2, 3, 4]);
            sound.release(0);
            let (plays, stops, unloads, _) = fake.snapshot();
            assert_eq!(plays.len(), 12);
            // Dropping the clip then stops only the tracked newest
            // eight: each stream was stopped exactly once.
            assert_eq!(stops, [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]);
            assert_eq!(unloads, [1]);
        });
    }

    #[test]
    fn a_long_stream_is_stopped_when_short_plays_evict_it() {
        offered(|sound, fake, call| {
            for id in [0_u64, 1] {
                assert_eq!(
                    call("Sound.load", vec![HostValue::String("beep.wav".into())]),
                    Ok(HostCall::Done(clip(id)))
                );
            }
            // One long play of the first clip, then eight short
            // plays of the second. The short ones end between the
            // calls, with no stop from the program: they free their
            // places in the pool but not in the tracked record.
            assert_eq!(
                call("Sound.play", play_args(0, 1.0, 1.0)),
                Ok(HostCall::Done(HostValue::Int(1)))
            );
            for stream in 2..=9_i64 {
                assert_eq!(
                    call("Sound.play", play_args(1, 0.5, 1.0)),
                    Ok(HostCall::Done(HostValue::Int(stream)))
                );
            }
            // The eighth short play is the ninth tracked stream:
            // making room for it stopped the long one, once.
            let (_, stops, unloads, _) = fake.snapshot();
            assert_eq!(stops, [1]);
            assert_eq!(unloads, Vec::<i32>::new());
            // Dropping the short clip stops its eight tracked
            // plays; dropping the long clip stops nothing more.
            sound.release(1);
            sound.release(0);
            let (_, stops, unloads, _) = fake.snapshot();
            assert_eq!(stops, [1, 2, 3, 4, 5, 6, 7, 8, 9]);
            assert_eq!(unloads, [2, 1]);
        });
    }

    fn music_args(name: &str, volume: f64, repeat: bool) -> Vec<HostValue> {
        vec![
            HostValue::String(name.into()),
            HostValue::Float(volume),
            HostValue::Bool(repeat),
        ]
    }

    #[test]
    fn music_refusals_leave_the_music_alone() {
        offered(|_, fake, call| {
            let long = "n".repeat(MAX_NAME + 1);
            for (name, volume, want) in [
                ("missing.ogg", 0.5, NOT_THERE),
                ("big.ogg", 0.5, MUSIC_TOO_BIG),
                ("broken.ogg", 0.5, FAILED),
                ("../up.ogg", 0.5, BAD_PATH),
                (long.as_str(), 0.5, BAD_NAME),
                ("theme.ogg", 1.5, BAD_VOLUME),
                ("theme.ogg", f64::NAN, BAD_VOLUME),
            ] {
                assert_eq!(
                    call("Sound.play_music", music_args(name, volume, true)),
                    Err(want),
                    "{name:?} {volume:?}"
                );
            }
            assert_eq!(
                call("Sound.music_volume", vec![HostValue::Float(-0.5)]),
                Err(BAD_VOLUME)
            );
            assert_eq!(fake.music(), []);
        });
    }

    #[test]
    fn music_takes_no_clip_and_no_stream() {
        offered(|_, fake, call| {
            for want in 0..MAX_CLIPS as u64 {
                assert_eq!(
                    call("Sound.load", vec![HostValue::String("beep.wav".into())]),
                    Ok(HostCall::Done(clip(want)))
                );
            }
            assert_eq!(
                call("Sound.play_music", music_args("theme.ogg", 0.5, true)),
                Ok(HostCall::Done(HostValue::Void))
            );
            for _ in 0..MAX_STREAMS {
                assert!(call("Sound.play", play_args(0, 0.5, 1.0)).is_ok());
            }
            let (_, stops, _, _) = fake.snapshot();
            assert_eq!(stops, Vec::<i32>::new());
            assert_eq!(fake.music(), [Music::Play("theme.ogg".into(), 0.5, true)]);
        });
    }

    #[test]
    fn child_vms_have_no_sound() {
        without_sound(|registry| {
            for function in registry.functions() {
                let args: Vec<HostValue> = function
                    .params
                    .iter()
                    .map(|param| match param {
                        HostType::Float => HostValue::Float(1.0),
                        HostType::Int => HostValue::Int(1),
                        HostType::Bool => HostValue::Bool(true),
                        HostType::Resource(_) => HostValue::Resource(0),
                        _ => HostValue::String(String::new()),
                    })
                    .collect();
                assert_eq!((function.call)(args), Err(NO_SOUND), "{}", function.key);
            }
        });
    }

    const PROGRAM: &[u8] = include_bytes!("../../../../fixtures/android/sound.agcb");

    /// Runs the fixture program over `fake`; `Err` when the VM panicked.
    fn run_fixture(fake: &Fake) -> std::thread::Result<(Result<(), String>, Vec<String>)> {
        let surface = std::sync::Arc::new(Surface::new());
        assert!(surface.begin(0));
        surface.resize(400.0, 800.0, 800.0);
        let log = std::sync::Arc::new(Mutex::new(Vec::new()));
        let result = std::thread::scope(|scope| {
            let ui_surface = std::sync::Arc::clone(&surface);
            scope.spawn(move || {
                while !matches!(ui_surface.take(), Taken::Ended) {
                    std::thread::yield_now();
                }
            });
            let out = std::sync::Arc::clone(&log);
            let running = || {
                crate::run::run(
                    PROGRAM,
                    surface.clone(),
                    None,
                    None,
                    Some(fake),
                    None,
                    None,
                    std::sync::Arc::new(move |line| out.lock().unwrap().push(line.to_string())),
                )
            };
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(running));
            surface.end();
            result
        })?;
        let lines = log.lock().unwrap().clone();
        Ok((result, lines))
    }

    #[test]
    fn a_panic_releases_the_sound() {
        let fake = Fake {
            panics: true,
            ..Fake::new()
        };
        assert!(run_fixture(&fake).is_err());
        let (_, _, unloads, released) = fake.snapshot();
        assert_eq!(unloads, [1, 2]);
        assert!(released);
    }

    #[test]
    fn the_fixture_program_runs_over_the_bridge() {
        let fake = Fake::new();
        let (result, lines) = run_fixture(&fake).unwrap();
        assert_eq!(result, Ok(()));
        assert_eq!(lines, ["streams 1 2", "reloaded", "3"]);
        assert_eq!(
            fake.music(),
            [
                Music::Play("theme.ogg".into(), 0.5, true),
                Music::Volume(0.25),
                Music::Pause(true),
                Music::Pause(false),
                Music::Play("theme.ogg".into(), 1.0, false),
                Music::Stop,
            ]
        );
        let (plays, stops, unloads, released) = fake.snapshot();
        assert_eq!(
            plays,
            [
                (1, 0.5_f32.to_bits(), 1.0_f32.to_bits()),
                (1, 1.0_f32.to_bits(), 2.0_f32.to_bits()),
                (2, 0.25_f32.to_bits(), 0.5_f32.to_bits()),
            ]
        );
        // The second stop of stream 1 reaches the pool (a no-op
        // there); dropping the first clip stops stream 2, and the
        // end of the run stops stream 3 and releases the pool.
        assert_eq!(stops, [1, 1, 2, 3]);
        assert_eq!(unloads, [1, 2]);
        assert!(released);
    }
}
