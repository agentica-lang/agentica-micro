//! The UI kit (`boards/android/ui.agc`), with the test in the place of the
//! Java side: it takes the trees and says what was pressed.

use crate::run::tests::play_with;
use crate::surface::{Event, Surface, Taken};

const WIDGETS: &[u8] = include_bytes!("../../../../fixtures/android/widgets.agcb");

// Their numbers in the first tree of widgets.agc.
const ADD: i32 = 5;
const DROP_1: i32 = 11;
const TITLE: i32 = 3;

/// Takes frames until the tree of this version.
fn tree(surface: &Surface, version: u32) -> Vec<u32> {
    loop {
        match surface.take() {
            Taken::Frame(frame) if frame.get(1) == Some(&version) => return frame.to_vec(),
            Taken::Ended => panic!("the program ended"),
            _ => std::thread::yield_now(),
        }
    }
}

/// Goes back at the end of a test, also of one that failed.
struct Leave<'a>(&'a Surface);

impl Drop for Leave<'_> {
    fn drop(&mut self) {
        while self.0.take() != Taken::Ended {
            self.0.push(Event::Back);
            std::thread::yield_now();
        }
    }
}

fn play<T: Send>(hand: impl FnOnce(&Surface) -> T + Send) -> (T, Vec<String>) {
    let (result, seen, log) = play_with(WIDGETS, |surface, _| {
        let _leave = Leave(surface);
        hand(surface)
    });
    assert_eq!(result, Ok(()));
    (seen, log)
}

/// `just android` checks that Java reads the same words.
#[test]
fn a_tree_is_the_words_that_java_reads() {
    let (words, _) = play(|surface| tree(surface, 1));
    let hex: Vec<String> = words.iter().map(|word| format!("{word:x}")).collect();
    let expected = include_str!("../../../../fixtures/android/widgets.frame");
    assert_eq!(hex, expected.split_whitespace().collect::<Vec<_>>());
}

#[test]
fn a_press_is_for_the_tree_that_was_on_the_screen() {
    let ((), log) = play(|surface| {
        tree(surface, 1);
        surface.push(Event::Widget(1, DROP_1));
        tree(surface, 2);
        // The second item is in the place of the first now, and these two
        // presses came before the user saw it.
        surface.push(Event::Widget(1, DROP_1));
        tree(surface, 3);
        surface.push(Event::Widget(1, ADD));
        tree(surface, 4);
        surface.push(Event::Widget(4, DROP_1));
        tree(surface, 5);
        // No such tree, no such widget, and one that says nothing.
        surface.push(Event::Widget(9, ADD));
        surface.push(Event::Widget(5, 99));
        surface.push(Event::Widget(5, TITLE));
        surface.push(Event::Widget(5, ADD));
        tree(surface, 6);
    });
    assert_eq!(
        log,
        [
            "Msg.Drop(1)",
            "Msg.Drop(1)",
            "Msg.Add",
            "Msg.Drop(2)",
            "Msg.Add"
        ]
    );
}

#[test]
fn a_tree_that_shows_the_same_has_a_version_of_its_own() {
    let (again, log) = play(|surface| {
        tree(surface, 1);
        surface.push(Event::Widget(1, DROP_1));
        let before = tree(surface, 2);
        // It is gone, so nothing changes.
        surface.push(Event::Widget(1, DROP_1));
        let again = tree(surface, 3);
        // No message, no frame.
        surface.push(Event::Down(1.0, 1.0));
        surface.resize(400.0, 700.0, 800.0);
        while surface.has_event() {
            std::thread::yield_now();
        }
        let more = (0..100_000).filter(|_| {
            std::thread::yield_now();
            surface.take() != Taken::Nothing
        });
        (before[2..] == again[2..], more.count())
    });
    assert_eq!((again, log.len()), ((true, 0), 2));
}

#[test]
fn a_wrong_tree_is_an_error_and_never_shows() {
    let bytes = include_bytes!("../../../../fixtures/android/trees.agcb");
    let (result, frames, log) = play_with(bytes, |surface, _| {
        let mut frames = Vec::new();
        loop {
            match surface.take() {
                Taken::Frame(frame) => frames.push(frame.to_vec()),
                Taken::Nothing => std::thread::yield_now(),
                Taken::Ended => return frames,
            }
        }
    });
    let failure = result.unwrap_err();
    assert!(failure.contains("RUNTIME-HOST"), "{failure}");
    assert_eq!(frames, [[1, 7]]);
    let refused: Vec<&String> = log
        .iter()
        .filter(|line| line.starts_with("task crashed"))
        .collect();
    assert_eq!(refused.len(), 5, "{log:?}");
}
