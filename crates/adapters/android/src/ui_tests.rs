//! The UI kit (`boards/android/ui.agc`), with the test in the place of the
//! Java side: it takes the trees and says what was pressed.

use crate::run::tests::play_with;
use crate::surface::{Event, Surface, Taken, Widget};

const WIDGETS: &[u8] = include_bytes!("../../../../fixtures/android/widgets.agcb");

// Their numbers in the first tree of widgets.agc.
const ADD: i32 = 5;
const DROP_1: i32 = 11;
const TITLE: i32 = 3;
const WEB: i32 = 21;

const STORYBOOK: &[u8] = include_bytes!("../../../../fixtures/android/storybook.agcb");
const VALUES: &[u8] = include_bytes!("../../../../fixtures/android/values.agcb");

// Their numbers in the tree of values.agc.
const NAME: i32 = 3;
const SIZE: i32 = 7;
const NO_SIZE: i32 = 9;
const LEVEL: i32 = 12;

fn press(tree: i32, number: i32) -> Event {
    value(tree, number, 0, 0, "")
}

fn value(tree: i32, number: i32, serial: i32, value: i32, text: &str) -> Event {
    Event::Widget(Widget {
        tree,
        number,
        serial,
        value,
        text: text.into(),
    })
}

/// Takes frames until the tree of this version.
fn tree(surface: &Surface, version: u32) -> Vec<u32> {
    frame(surface, |frame| frame.get(1) == Some(&version))
}

fn frame(surface: &Surface, is_it: impl Fn(&[u32]) -> bool) -> Vec<u32> {
    loop {
        match surface.take() {
            Taken::Frame(frame) if is_it(&frame.words) => return frame.words.clone(),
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

fn play<T: Send>(program: &[u8], hand: impl FnOnce(&Surface) -> T + Send) -> (T, Vec<String>) {
    let (result, seen, log) = play_with(program, |surface, _| {
        let _leave = Leave(surface);
        hand(surface)
    });
    assert_eq!(result, Ok(()));
    (seen, log)
}

/// `just android-java-check` checks that Java reads the same words.
#[test]
fn a_tree_is_the_words_that_java_reads() {
    for (program, expected) in [
        (
            WIDGETS,
            include_str!("../../../../fixtures/android/widgets.frame"),
        ),
        (
            VALUES,
            include_str!("../../../../fixtures/android/values.frame"),
        ),
    ] {
        let (words, _) = play(program, |surface| tree(surface, 1));
        let hex: Vec<String> = words.iter().map(|word| format!("{word:x}")).collect();
        assert_eq!(hex, expected.split_whitespace().collect::<Vec<_>>());
    }
}

#[test]
fn a_press_is_for_the_tree_that_was_on_the_screen() {
    let ((), log) = play(WIDGETS, |surface| {
        tree(surface, 1);
        surface.push(press(1, DROP_1));
        tree(surface, 2);
        // The second item is in the place of the first now, and these two
        // presses came before the user saw it.
        surface.push(press(1, DROP_1));
        tree(surface, 3);
        surface.push(press(1, ADD));
        tree(surface, 4);
        surface.push(press(4, DROP_1));
        tree(surface, 5);
        // No such tree, no such widget, and one that says nothing.
        surface.push(press(9, ADD));
        surface.push(press(5, 99));
        surface.push(press(5, TITLE));
        surface.push(press(5, ADD));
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
    let (again, log) = play(WIDGETS, |surface| {
        tree(surface, 1);
        surface.push(press(1, DROP_1));
        let before = tree(surface, 2);
        // It is gone, so nothing changes.
        surface.push(press(1, DROP_1));
        let again = tree(surface, 3);
        // No message, no frame.
        surface.push(Event::Down(0, 1.0, 1.0));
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

/// `EchoCheck`, in `just android-java-check`, has what a widget does with the
/// number.
#[test]
fn a_tree_says_the_last_value_it_answers() {
    let ((), log) = play(VALUES, |surface| {
        let first = tree(surface, 1);
        surface.push(value(1, NAME, 1, 0, "ñandú 😀"));
        assert_eq!(tree(surface, 2)[2], 1);
        // Too long: the tree is the same, and says that it heard it.
        surface.push(value(2, NAME, 2, 0, "ñandú 😀 y"));
        assert_eq!(tree(surface, 3)[2], 2);
        // Options that are not there.
        surface.push(value(3, SIZE, 3, 3, ""));
        assert_eq!(tree(surface, 4)[2], 3);
        surface.push(value(4, NO_SIZE, 4, 0, ""));
        assert_eq!(tree(surface, 5)[2], 4);
        assert_eq!(first[2], 0);
    });
    assert_eq!(log, ["Msg.Name(\"ñandú 😀\")", "Msg.Name(\"ñandú 😀 y\")"]);
}

#[test]
fn web_events_are_the_news_of_the_page() {
    let ((), log) = play(WIDGETS, |surface| {
        tree(surface, 1);
        // Serial 0, as a press: news, not a value. The code is in the value.
        surface.push(value(1, WEB, 0, 0, "https://example.com/"));
        tree(surface, 2);
        surface.push(value(1, WEB, 0, 1, "https://example.com/\nDNS failed"));
        tree(surface, 3);
        surface.push(value(1, WEB, 0, 2, "ñandú 😀"));
        tree(surface, 4);
        surface.push(value(1, WEB, 0, 3, "Example"));
        tree(surface, 5);
        // A code that is not news says nothing, and the next one still comes.
        surface.push(value(1, WEB, 0, 9, "anything"));
        surface.push(value(1, WEB, 0, 2, "again"));
        tree(surface, 6);
    });
    assert_eq!(
        log,
        [
            "Msg.Web(WebEvent.Loaded(\"https://example.com/\"))",
            "Msg.Web(WebEvent.Failed(\"https://example.com/\", \"DNS failed\"))",
            "Msg.Web(WebEvent.Message(\"ñandú 😀\"))",
            "Msg.Web(WebEvent.Title(\"Example\"))",
            "Msg.Web(WebEvent.Message(\"again\"))",
        ]
    );
}

#[test]
fn unread_values_of_a_widget_come_as_the_last_one() {
    let surface = Surface::new();
    let (old, new) = (value(1, NAME, 1, 0, "a"), value(1, NAME, 2, 0, "ab"));
    let others = [value(1, LEVEL, 3, 7, ""), press(1, NAME), press(1, NAME)];
    for event in [&old, &new].into_iter().chain(&others) {
        surface.push(event.clone());
    }
    let read: Vec<Event> = std::iter::from_fn(|| surface.pop()).collect();
    assert_eq!(read[0], new);
    assert_eq!(read[1..], others);
}

#[test]
fn a_long_drag_is_for_the_tree_it_started_in() {
    let ((), log) = play(VALUES, |surface| {
        tree(surface, 1);
        for step in 1..=100 {
            surface.push(value(1, LEVEL, step, step, ""));
            tree(surface, 1 + step as u32);
        }
    });
    assert_eq!(log.len(), 100);
    assert_eq!(log[99], "Msg.Level(1.0)");
}

/// A widget of a frame: its kind, its flags, its value and its texts.
type Shown = (u32, u32, u32, Vec<String>);

const BOX: u32 = 2;
const CHOICE: u32 = 9;
const PROGRESS: u32 = 11;
const WEB_KIND: u32 = 13;

/// What the user can send with it.
fn values((kind, _, _, texts): &Shown) -> Vec<i32> {
    match kind {
        6 if texts != &["Back"] => vec![0],
        7 | 8 => vec![1, 0],
        &CHOICE => (0..texts.len() as i32).collect(),
        10 => vec![0, 500, 1000],
        12 => vec![0],
        // The news of a web page, by its code (see wire.agc).
        &WEB_KIND => vec![0, 1, 2, 3],
        _ => vec![],
    }
}

fn widgets(frame: &[u32]) -> Vec<Shown> {
    let mut words = frame[3..].iter().copied();
    let mut widgets = Vec::new();
    while let Some(kind) = words.next() {
        let [flags, value, _, count] = std::array::from_fn(|_| words.next().unwrap());
        let mut text = || {
            let length = words.next().unwrap() as usize;
            let bytes = words.by_ref().take(length.div_ceil(4));
            let mut bytes: Vec<u8> = bytes.flat_map(u32::to_le_bytes).collect();
            bytes.truncate(length);
            String::from_utf8(bytes).unwrap()
        };
        widgets.push((kind, flags, value, (0..count).map(|_| text()).collect()));
    }
    widgets
}

/// Uses each control of each page with every option, and the component of the
/// page after each.
#[test]
fn the_storybook_plays_to_its_end() {
    let mut kinds = std::collections::BTreeSet::new();
    let mut scripts = std::collections::BTreeSet::new();
    let mut pages = 0;
    let mut empty_choices = 0;
    let mut texts = std::collections::BTreeSet::new();
    let ((), _) = play(STORYBOOK, |surface| {
        let mut version = 1;
        let mut shown = widgets(&tree(surface, 1));
        let mut serial = 0;
        // A press has a number here too: ticks make trees of their own.
        let mut send = |number: usize, sent: i32| {
            serial += 1;
            surface.push(value(
                version,
                number as i32,
                serial,
                sent,
                "ñandú 😀 and more",
            ));
            let frame = frame(surface, |frame| frame.get(2) == Some(&(serial as u32)));
            version = frame[1] as i32;
            let shown = widgets(&frame);
            kinds.extend(shown.iter().map(|widget| widget.0));
            scripts.extend(
                shown
                    .iter()
                    .filter(|widget| widget.0 == WEB_KIND)
                    .map(|widget| widget.1 & 64),
            );
            texts.extend(shown.iter().flat_map(|widget| widget.3.clone()));
            let is_empty = |widget: &&Shown| widget.0 == CHOICE && widget.3.is_empty();
            empty_choices += shown.iter().filter(is_empty).count();
            shown
        };
        let opens: Vec<usize> = (0..shown.len())
            .filter(|&number| shown[number].3 == ["Open"])
            .collect();
        for open in opens {
            pages += 1;
            shown = send(open, 0);
            // The first box under the header, up to the next one.
            let stage = |shown: &[Shown]| {
                let is_used = |&number: &usize| !values(&shown[number]).is_empty();
                let inside = (8..shown.len()).take_while(|&number| shown[number].0 != BOX);
                inside.filter(is_used).collect::<Vec<_>>()
            };
            for number in stage(&shown) {
                for sent in values(&shown[number]) {
                    shown = send(number, sent);
                }
            }
            let after = stage(&shown).last().map_or(8, |number| number + 1);
            let controls = shown[after..].to_vec();
            for control in controls {
                for sent in values(&control) {
                    let is_it = |shown: &Shown| (shown.0, &shown.3) == (control.0, &control.3);
                    let number = shown.iter().rposition(is_it).unwrap();
                    shown = send(number, sent);
                    if control.3 == ["Moving"] && sent == 1 {
                        let bar =
                            |shown: &[Shown]| shown.iter().find(|it| it.0 == PROGRESS).cloned();
                        frame(surface, |frame| bar(&widgets(frame)) != bar(&shown));
                    }
                    if let Some(&number) = stage(&shown).first() {
                        let last = *values(&shown[number]).last().unwrap();
                        shown = send(number, last);
                    }
                }
            }
            let back = shown.iter().position(|widget| widget.3 == ["Back"]);
            send(back.unwrap(), 0);
        }
    });
    assert_eq!(pages, 12);
    assert!(empty_choices > 0);
    for text in [
        "Msg.Picked(11)",
        "Msg.Moved(100.0)",
        "ÑANDÚ 😀 AND MORE",
        "ñandú 😀 ",
    ] {
        assert!(texts.contains(text), "{text}");
    }
    assert_eq!(kinds, (0..14).collect(), "each widget has a page");
    assert_eq!(
        scripts,
        [0, 64].into_iter().collect(),
        "the web page's JavaScript flag, off and on"
    );
}

#[test]
fn a_wrong_tree_is_an_error_and_never_shows() {
    let bytes = include_bytes!("../../../../fixtures/android/trees.agcb");
    let (result, frames, log) = play_with(bytes, |surface, _| {
        let mut frames = Vec::new();
        loop {
            match surface.take() {
                Taken::Frame(frame) => frames.push(frame.words.clone()),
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
