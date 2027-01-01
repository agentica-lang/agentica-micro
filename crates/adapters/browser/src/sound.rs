//! The calls of `Sound` that wait for the page, as the files of `assets` come
//! from the network.

use std::cell::RefCell;

use micro_hosted::heap;
use micro_hosted::sound::{Calls, Player, Sound, music_asked};
use micro_ports::{HostCall, HostValue};

/// `Canvas` counts its tickets from 0 and `Store` from 1 << 62.
const FIRST_TICKET: u64 = 1 << 61;

/// What the page is asked for, under the number of the call. Its answers are
/// those of `sound::Ops`.
pub trait Page: Player {
    fn ask_clip(&self, number: u32, name: &str);
    fn ask_music(&self, number: u32, name: &str, volume: f32, repeat: bool);
}

pub struct Sounds<'a> {
    page: &'a dyn Page,
    sound: Sound<'a, dyn Page + 'a>,
    state: RefCell<State>,
}

#[derive(Default)]
struct State {
    calls: u32,
    /// In the order of the calls.
    parked: Vec<Parked>,
}

struct Parked {
    number: u32,
    /// For a clip, and not for the music.
    clip: bool,
    answer: Option<i32>,
    cancelled: bool,
}

fn ticket(number: u32) -> u64 {
    FIRST_TICKET + u64::from(number)
}

impl<'a> Sounds<'a> {
    pub fn new(page: &'a dyn Page) -> Self {
        Self {
            page,
            sound: Sound::with_player(page),
            state: RefCell::default(),
        }
    }

    pub fn calls(&self) -> Calls<'_> {
        self.sound.calls_with(
            |name| self.park(true, |number| self.page.ask_clip(number, name)),
            |name, volume, repeat| {
                let ask = |number| self.page.ask_music(number, name, volume, repeat);
                self.park(false, ask)
            },
        )
    }

    fn park(&self, clip: bool, ask: impl FnOnce(u32)) -> Result<HostCall, &'static str> {
        let state = &mut *self.state.borrow_mut();
        let number = state.calls;
        state.calls += 1;
        heap::host_io(|| {
            ask(number);
            state.parked.push(Parked {
                number,
                clip,
                answer: None,
                cancelled: false,
            });
        });
        Ok(HostCall::Pending(ticket(number)))
    }

    pub fn answered(&self, number: u32, answer: i32) {
        let parked = &mut self.state.borrow_mut().parked;
        if let Some(call) = parked.iter_mut().find(|call| call.number == number) {
            call.answer = Some(answer);
        }
    }

    /// A call that has its answer: its ticket, and what it returns.
    pub fn over(&self) -> Option<(u64, Result<HostValue, &'static str>)> {
        let parked = &mut self.state.borrow_mut().parked;
        loop {
            let at = parked.iter().position(|call| call.answer.is_some())?;
            let call = parked.remove(at);
            let answer = call.answer?;
            let outcome = if call.clip {
                self.sound.loaded(answer)
            } else {
                music_asked(answer)
            };
            if !call.cancelled {
                return Some((ticket(call.number), outcome));
            }
            if let Ok(HostValue::Resource(clip)) = outcome {
                self.sound.release(clip);
            }
        }
    }

    /// The task of this call is gone. The page goes on: its clip counts until it
    /// answers, and the music starts.
    pub fn cancel(&self, gone: u64) {
        let parked = &mut self.state.borrow_mut().parked;
        if let Some(call) = parked.iter_mut().find(|call| ticket(call.number) == gone) {
            call.cancelled = true;
        }
    }

    /// Forgets a clip the program has dropped.
    pub fn release(&self, clip: u64) {
        self.sound.release(clip);
    }
}

#[cfg(test)]
pub mod tests {
    use micro_hosted::sound::{MAX_CLIPS, MUSIC_TOO_BIG, NOT_THERE, TOO_MANY_CLIPS};

    use super::*;

    #[derive(Default)]
    pub struct Fake(RefCell<Vec<String>>);

    impl Fake {
        fn note(&self, what: String) {
            self.0.borrow_mut().push(what);
        }
    }

    impl Player for Fake {
        fn play(&self, _: i32, _: f32, _: f32) -> i32 {
            1
        }

        fn stop(&self, _: i32) {}

        fn unload(&self, sound_id: i32) {
            self.note(format!("unload {sound_id}"));
        }

        fn music_volume(&self, _: f32) {}

        fn pause_music(&self, _: bool) {}

        fn stop_music(&self) {}

        fn release(&self) {}
    }

    impl Page for Fake {
        fn ask_clip(&self, number: u32, name: &str) {
            self.note(format!("{number} {name}"));
        }

        fn ask_music(&self, number: u32, name: &str, volume: f32, repeat: bool) {
            self.note(format!("{number} {name} {volume} {repeat}"));
        }
    }

    #[test]
    fn a_load_waits_for_its_own_answer_and_counts_until_it_has_one() {
        let page = Fake::default();
        let sounds = Sounds::new(&page);
        let calls = sounds.calls();
        let [load, _, _, play_music, ..] = calls.functions();
        let text = |text: &str| HostValue::String(text.into());
        let parked = |number| Ok(HostCall::Pending(ticket(number)));
        let music = vec![text("m"), HostValue::Float(0.5), HostValue::Bool(true)];
        assert_eq!((play_music.call)(music), parked(0));
        for number in 1..=MAX_CLIPS as u32 {
            assert_eq!((load.call)(vec![text("c")]), parked(number));
        }
        assert_eq!((load.call)(vec![text("c")]), Err(TOO_MANY_CLIPS));
        let asked = page.0.take();
        assert_eq!(
            (asked.len(), &asked[..2]),
            (1 + MAX_CLIPS, &["0 m 0.5 true".into(), "1 c".into()][..])
        );

        // The page still has the clip of a load that is cancelled.
        sounds.cancel(ticket(2));
        assert_eq!((load.call)(vec![text("c")]), Err(TOO_MANY_CLIPS));
        assert_eq!(sounds.over(), None);
        for (number, answer) in [(3, 30), (2, 20), (1, -1), (0, -2)] {
            sounds.answered(number, answer);
        }
        let clip = Ok(HostValue::Resource(1));
        assert_eq!(sounds.over(), Some((ticket(0), Err(MUSIC_TOO_BIG))));
        assert_eq!(sounds.over(), Some((ticket(1), Err(NOT_THERE))));
        assert_eq!(sounds.over(), Some((ticket(3), clip)));
        assert_eq!(
            (sounds.over(), page.0.take()),
            (None, vec!["unload 20".into()])
        );
        for number in [17, 18] {
            assert_eq!((load.call)(vec![text("c")]), parked(number));
        }
        assert_eq!((load.call)(vec![text("c")]), Err(TOO_MANY_CLIPS));
    }
}
