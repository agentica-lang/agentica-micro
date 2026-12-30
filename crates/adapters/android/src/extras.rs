//! The `Phone` host module (`boards/android/phone.agc`): opening a url,
//! sharing text, the clipboard, the language, a vibration and the motion
//! sensors, through the `Ops` bridge that `Extras.java` answers. Every call is
//! charged to the limits of `phone.agc` before the bridge is touched.
//! The sensors themselves come back as `Event.Sensor` (see `event.rs` of
//! `micro-canvas`); this module only turns them on and off.

use micro_hosted::heap;
use micro_ports::{
    HostCall, HostFunction, HostNode, HostRegistry, HostReturn, HostTree, HostType, HostValue,
};

/// The longest text of `open_url`, `share_text`, `clipboard_set` and
/// `clipboard_get`, in UTF-8 bytes.
pub const MAX_TEXT: usize = 64 * 1024;
/// The longest tag of `language`, in bytes; a longer one reads as "und".
const MAX_TAG: usize = 256;
/// The longest vibration, in milliseconds.
pub const MAX_MS: i64 = 10_000;

/// The bridge to Java. `clipboard_get` writes what is on the clipboard
/// into `out` (cut at its length) and gives how many bytes it wrote, or
/// -1 when the phone gives nothing. `language` writes the tag, "und" for
/// no language, and gives its length, or -1 when it does not fit or cannot
/// be read.
pub trait Ops {
    fn open_url(&self, url: &str);
    fn share_text(&self, text: &str);
    fn clipboard_set(&self, text: &str);
    fn clipboard_get(&self, out: &mut [u8]) -> i32;
    fn language(&self, out: &mut [u8]) -> i32;
    fn vibrate(&self, ms: i64);
    fn sensors(&self, on: bool);
    /// Stops the sensors, once the program is over.
    fn release(&self);
}

const ARGUMENTS: &str = "unexpected arguments";
const BAD_TEXT: &str = "a text is 1 to 65536 bytes, without NUL";
const BAD_MS: &str = "a vibration is 0 to 10000 ms";
const FAILED: &str = "the phone could not do that";
const NO_PHONE: &str = "only the first VM has Phone";

type Call = Result<HostCall, &'static str>;

pub struct Phone<'a> {
    ops: &'a dyn Ops,
    released: std::cell::Cell<bool>,
}

/// Dropping the phone stops the sensors too, so a VM panic unwinding
/// through the run unregisters them as a finished program does;
/// `release` itself stops them only once, however it is reached.
impl Drop for Phone<'_> {
    fn drop(&mut self) {
        self.release();
    }
}

/// A text within the limits of `phone.agc`.
fn text(arg: &HostValue) -> Result<&str, &'static str> {
    let HostValue::String(text) = arg else {
        return Err(ARGUMENTS);
    };
    if text.is_empty() || text.len() > MAX_TEXT || text.contains('\0') {
        return Err(BAD_TEXT);
    }
    Ok(text)
}

fn done(value: HostValue) -> Call {
    Ok(HostCall::Done(value))
}

impl<'a> Phone<'a> {
    pub fn new(ops: &'a dyn Ops) -> Self {
        Self {
            ops,
            released: std::cell::Cell::new(false),
        }
    }

    /// Stops the sensors, as `Sound` releases its pool. Only the first
    /// call (or the drop, on a panic) reaches the bridge.
    pub fn release(&self) {
        if !self.released.replace(true) {
            heap::host_io(|| self.ops.release());
        }
    }

    fn send(&self, args: &[HostValue], what: impl Fn(&dyn Ops, &str)) -> Call {
        let [arg] = args else {
            return Err(ARGUMENTS);
        };
        let text = text(arg)?;
        heap::host_io(|| what(self.ops, text));
        done(HostValue::Void)
    }

    fn clipboard_get(&self, args: &[HostValue]) -> Call {
        if !args.is_empty() {
            return Err(ARGUMENTS);
        }
        let mut out = vec![0; MAX_TEXT];
        let written = heap::host_io(|| self.ops.clipboard_get(&mut out));
        let mut tree = HostTree::default();
        let mut push = |node| tree.try_push(node).map_err(|_| FAILED);
        match written {
            -1 => push(HostNode::Optional(false))?,
            found if found >= 0 && (found as usize) <= out.len() => {
                let mut bytes = &out[..found as usize];
                while std::str::from_utf8(bytes).is_err() && !bytes.is_empty() {
                    bytes = &bytes[..bytes.len() - 1];
                }
                let text = String::from_utf8(bytes.to_vec()).map_err(|_| FAILED)?;
                push(HostNode::Optional(true))?;
                push(HostNode::Scalar(HostValue::String(text)))?;
            }
            _ => return Err(FAILED),
        }
        done(HostValue::Compound(tree))
    }

    fn language(&self, args: &[HostValue]) -> Call {
        if !args.is_empty() {
            return Err(ARGUMENTS);
        }
        let mut out = [0; MAX_TAG];
        let written = heap::host_io(|| self.ops.language(&mut out));
        let tag = usize::try_from(written)
            .ok()
            .and_then(|length| std::str::from_utf8(out.get(..length)?).ok())
            .filter(|tag| !tag.is_empty())
            .unwrap_or("und");
        done(HostValue::String(tag.to_owned()))
    }

    fn vibrate(&self, args: &[HostValue]) -> Call {
        let [HostValue::Int(ms)] = args else {
            return Err(ARGUMENTS);
        };
        if !(0..=MAX_MS).contains(ms) {
            return Err(BAD_MS);
        }
        heap::host_io(|| self.ops.vibrate(*ms));
        done(HostValue::Void)
    }

    fn sensors(&self, args: &[HostValue]) -> Call {
        let [HostValue::Bool(on)] = args else {
            return Err(ARGUMENTS);
        };
        heap::host_io(|| self.ops.sensors(*on));
        done(HostValue::Void)
    }

    /// Runs `body` with the registry of the module; the VM that uses
    /// it lives inside `body`.
    pub fn with_functions<R>(&self, body: impl FnOnce(HostRegistry<'_>) -> R) -> R {
        with_registry(self, body)
    }
}

fn with_registry<R>(phone: &Phone<'_>, body: impl FnOnce(HostRegistry<'_>) -> R) -> R {
    use HostType::{Bool, Int, String, Void};
    let open_url = |args: Vec<HostValue>| phone.send(&args, |ops, text| ops.open_url(text));
    let share_text = |args: Vec<HostValue>| phone.send(&args, |ops, text| ops.share_text(text));
    let clipboard_set =
        |args: Vec<HostValue>| phone.send(&args, |ops, text| ops.clipboard_set(text));
    let clipboard_get = |args: Vec<HostValue>| phone.clipboard_get(&args);
    let language = |args: Vec<HostValue>| phone.language(&args);
    let vibrate = |args: Vec<HostValue>| phone.vibrate(&args);
    let sensors = |args: Vec<HostValue>| phone.sensors(&args);
    let calls: [&dyn Fn(Vec<HostValue>) -> Call; 7] = [
        &open_url,
        &share_text,
        &clipboard_set,
        &clipboard_get,
        &language,
        &vibrate,
        &sensors,
    ];
    let function = |key, params, returns, call| HostFunction {
        key,
        params,
        returns,
        call,
    };
    let functions = [
        function(
            "Phone.open_url",
            &[String],
            HostReturn::Value(Void),
            calls[0],
        ),
        function(
            "Phone.share_text",
            &[String],
            HostReturn::Value(Void),
            calls[1],
        ),
        function(
            "Phone.clipboard_set",
            &[String],
            HostReturn::Value(Void),
            calls[2],
        ),
        function(
            "Phone.clipboard_get",
            &[],
            HostReturn::Value(HostType::Optional(&String)),
            calls[3],
        ),
        function("Phone.language", &[], HostReturn::Value(String), calls[4]),
        function("Phone.vibrate", &[Int], HostReturn::Value(Void), calls[5]),
        function("Phone.sensors", &[Bool], HostReturn::Value(Void), calls[6]),
    ];
    body(HostRegistry::new(&functions))
}

/// Runs `body` with a `Phone` registry whose calls all fail, for
/// child VMs.
pub fn without_phone<R>(body: impl FnOnce(HostRegistry<'_>) -> R) -> R {
    use HostType::{Bool, Int, String, Void};
    let fail = |_: Vec<HostValue>| Err(NO_PHONE);
    let handler: &dyn Fn(Vec<HostValue>) -> Call = &fail;
    let function = |key, params, returns| HostFunction {
        key,
        params,
        returns,
        call: handler,
    };
    let functions = [
        function("Phone.open_url", &[String], HostReturn::Value(Void)),
        function("Phone.share_text", &[String], HostReturn::Value(Void)),
        function("Phone.clipboard_set", &[String], HostReturn::Value(Void)),
        function(
            "Phone.clipboard_get",
            &[],
            HostReturn::Value(HostType::Optional(&String)),
        ),
        function("Phone.language", &[], HostReturn::Value(String)),
        function("Phone.vibrate", &[Int], HostReturn::Value(Void)),
        function("Phone.sensors", &[Bool], HostReturn::Value(Void)),
    ];
    body(HostRegistry::new(&functions))
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    type Recorded = (
        Vec<String>,
        Vec<String>,
        Vec<String>,
        Vec<i64>,
        Vec<bool>,
        bool,
    );

    /// The bridge in memory: what was opened, shared and copied, the
    /// vibrations, the sensor switches, and one clipboard to read.
    struct Fake {
        state: Mutex<FakeState>,
    }

    #[derive(Default)]
    struct FakeState {
        opened: Vec<String>,
        shared: Vec<String>,
        copied: Vec<String>,
        clipboard: Option<String>,
        language: Option<Vec<u8>>,
        vibrations: Vec<i64>,
        switches: Vec<bool>,
        released: bool,
        release_calls: i32,
    }

    impl Fake {
        fn new(clipboard: Option<&str>) -> Self {
            Self {
                state: Mutex::new(FakeState {
                    clipboard: clipboard.map(str::to_owned),
                    ..FakeState::default()
                }),
            }
        }

        fn snapshot(&self) -> Recorded {
            let state = self.state.lock().unwrap();
            (
                state.opened.clone(),
                state.shared.clone(),
                state.copied.clone(),
                state.vibrations.clone(),
                state.switches.clone(),
                state.released,
            )
        }
    }

    impl Ops for Fake {
        fn open_url(&self, url: &str) {
            self.state.lock().unwrap().opened.push(url.to_owned());
        }

        fn share_text(&self, text: &str) {
            self.state.lock().unwrap().shared.push(text.to_owned());
        }

        fn clipboard_set(&self, text: &str) {
            let mut state = self.state.lock().unwrap();
            state.clipboard = Some(text.to_owned());
            state.copied.push(text.to_owned());
        }

        fn clipboard_get(&self, out: &mut [u8]) -> i32 {
            let state = self.state.lock().unwrap();
            let Some(text) = &state.clipboard else {
                return -1;
            };
            let bytes = text.as_bytes();
            let written = bytes.len().min(out.len());
            out[..written].copy_from_slice(&bytes[..written]);
            written as i32
        }

        fn language(&self, out: &mut [u8]) -> i32 {
            let state = self.state.lock().unwrap();
            let Some(tag) = &state.language else {
                return -1;
            };
            let written = tag.len().min(out.len());
            out[..written].copy_from_slice(&tag[..written]);
            tag.len() as i32
        }

        fn vibrate(&self, ms: i64) {
            self.state.lock().unwrap().vibrations.push(ms);
        }

        fn sensors(&self, on: bool) {
            self.state.lock().unwrap().switches.push(on);
        }

        fn release(&self) {
            let mut state = self.state.lock().unwrap();
            state.released = true;
            state.release_calls += 1;
        }
    }

    fn text_arg(text: &str) -> Vec<HostValue> {
        vec![HostValue::String(text.to_owned())]
    }

    fn optional(text: Option<&str>) -> Call {
        let mut tree = HostTree::default();
        tree.try_push(HostNode::Optional(text.is_some())).unwrap();
        if let Some(text) = text {
            tree.try_push(HostNode::Scalar(HostValue::String(text.to_owned())))
                .unwrap();
        }
        Ok(HostCall::Done(HostValue::Compound(tree)))
    }

    /// Runs `body` with the registry over `fake` and a caller by key.
    fn offered(
        clipboard: Option<&str>,
        body: impl FnOnce(&Phone<'_>, &Fake, &dyn Fn(&str, Vec<HostValue>) -> Call),
    ) {
        let fake = Fake::new(clipboard);
        let phone = Phone::new(&fake);
        phone.with_functions(|registry| {
            let call = |key: &str, args: Vec<HostValue>| {
                let function = registry
                    .functions()
                    .iter()
                    .find(|function| function.key == key)
                    .unwrap();
                (function.call)(args)
            };
            body(&phone, &fake, &call);
        });
    }

    #[test]
    fn the_caps_are_the_ones_phone_agc_names() {
        assert_eq!((MAX_TEXT, MAX_MS), (64 * 1024, 10_000));
    }

    #[test]
    fn opens_shares_copies_vibrates_and_switches_the_sensors() {
        offered(Some("on it"), |phone, fake, call| {
            for (key, text) in [
                ("Phone.open_url", "https://example.com/"),
                ("Phone.share_text", "hello"),
                ("Phone.clipboard_set", "copied"),
            ] {
                assert_eq!(
                    call(key, text_arg(text)),
                    Ok(HostCall::Done(HostValue::Void))
                );
            }
            assert_eq!(
                call("Phone.clipboard_get", vec![]),
                optional(Some("copied"))
            );
            assert_eq!(
                call("Phone.vibrate", vec![HostValue::Int(0)]),
                Ok(HostCall::Done(HostValue::Void))
            );
            assert_eq!(
                call("Phone.vibrate", vec![HostValue::Int(250)]),
                Ok(HostCall::Done(HostValue::Void))
            );
            for on in [true, false] {
                assert_eq!(
                    call("Phone.sensors", vec![HostValue::Bool(on)]),
                    Ok(HostCall::Done(HostValue::Void))
                );
            }
            phone.release();
            assert_eq!(
                fake.snapshot(),
                (
                    vec!["https://example.com/".to_owned()],
                    vec!["hello".to_owned()],
                    vec!["copied".to_owned()],
                    vec![0, 250],
                    vec![true, false],
                    true,
                )
            );
        });
    }

    /// The bridge is released once: an explicit release followed by the
    /// drop (the normal end) does not reach it twice, and the drop alone
    /// (a panic unwinding the run) still does.
    #[test]
    fn release_reaches_the_bridge_once_however_the_program_ends() {
        let fake = Fake::new(None);
        {
            let phone = Phone::new(&fake);
            phone.release();
            phone.release();
        }
        assert_eq!(fake.state.lock().unwrap().release_calls, 1);
        {
            let _phone = Phone::new(&fake);
        }
        assert_eq!(fake.state.lock().unwrap().release_calls, 2);
    }

    #[test]
    fn a_clipboard_with_nothing_on_it_reads_none() {
        offered(None, |_, _, call| {
            assert_eq!(call("Phone.clipboard_get", vec![]), optional(None));
        });
    }

    /// A clipboard text comes as it is: NUL and control characters in it
    /// are read back unchanged, not normalized away as typed input is.
    #[test]
    fn a_clipboard_text_with_nul_and_controls_reads_as_it_is() {
        offered(Some("a\0b\tc\nd"), |_, _, call| {
            assert_eq!(
                call("Phone.clipboard_get", vec![]),
                optional(Some("a\0b\tc\nd"))
            );
        });
    }

    /// An empty text on the clipboard (only another app can put it there:
    /// `clipboard_set` refuses one) reads as `some("")`, not `none`.
    #[test]
    fn an_empty_clipboard_text_reads_some_empty() {
        offered(Some(""), |_, _, call| {
            assert_eq!(call("Phone.clipboard_get", vec![]), optional(Some("")));
        });
    }

    /// A clipboard text cut at the cap in the middle of a multi-byte
    /// character reads up to that character, whole.
    #[test]
    fn a_clipboard_text_cut_mid_character_reads_to_its_boundary() {
        let mut text = "a".repeat(MAX_TEXT - 1);
        text.push('ñ');
        text.push('b');
        offered(Some(&text), |_, _, call| {
            assert_eq!(
                call("Phone.clipboard_get", vec![]),
                optional(Some(&"a".repeat(MAX_TEXT - 1)))
            );
        });
    }

    /// Each call asks the phone again, as the user may change the language, and
    /// an answer that is not a tag reads as "und".
    #[test]
    fn the_language_is_the_tag_that_the_phone_gives_now() {
        let long = [b'a'; MAX_TAG + 1];
        offered(None, |_, fake, call| {
            for (given, read) in [
                (Some(&b"zh-Hans-CN"[..]), "zh-Hans-CN"),
                (Some(b"ar-EG-u-nu-latn"), "ar-EG-u-nu-latn"),
                (None, "und"),
                (Some(b""), "und"),
                (Some(b"\xFF"), "und"),
                (Some(&long), "und"),
            ] {
                fake.state.lock().unwrap().language = given.map(<[u8]>::to_vec);
                assert_eq!(
                    call("Phone.language", vec![]),
                    Ok(HostCall::Done(HostValue::String(read.to_owned())))
                );
            }
            assert_eq!(
                call("Phone.language", vec![HostValue::Int(1)]),
                Err(ARGUMENTS)
            );
        });
    }

    #[test]
    fn a_program_reads_the_language_in_the_first_vm_only() {
        use crate::surface::{Event, Surface};
        use std::sync::Arc;

        let run = |phone: Option<&Fake>| {
            let surface = Arc::new(Surface::new());
            assert!(surface.begin(0));
            surface.resize(400.0, 800.0, 800.0);
            surface.push(Event::Back);
            let log = Arc::new(Mutex::new(Vec::new()));
            let result = std::thread::scope(|scope| {
                let run_surface = Arc::clone(&surface);
                let lines = Arc::clone(&log);
                let running = scope.spawn(move || {
                    crate::run::run(
                        include_bytes!("../../../../fixtures/android/language.agcb"),
                        run_surface,
                        None,
                        None,
                        None,
                        None,
                        phone.map(|fake| fake as &dyn Ops),
                        Arc::new(move |line| lines.lock().unwrap().push(line.to_string())),
                    )
                });
                while !running.is_finished() {
                    let _ = surface.take();
                    std::thread::yield_now();
                }
                running.join().unwrap()
            });
            let said = log.lock().unwrap().join("\n");
            (result, said)
        };
        let fake = Fake::new(None);
        fake.state.lock().unwrap().language = Some(b"pt-BR".to_vec());
        assert_eq!(run(Some(&fake)), (Ok(()), "pt-BR".to_owned()));
        let failure = run(None).0.unwrap_err();
        assert!(
            failure.contains("RUNTIME-HOST") && failure.contains(NO_PHONE),
            "{failure}"
        );
    }

    const PROGRAM: &[u8] = include_bytes!("../../../../fixtures/android/extras.agcb");

    type Shown = (u32, Vec<String>);

    /// The widgets of a tree frame with their texts, in tree order, as
    /// `ui_tests` reads them.
    fn shown(frame: &[u32]) -> Vec<Shown> {
        let mut words = frame[3..].iter().copied();
        let mut shown = Vec::new();
        while let Some(kind) = words.next() {
            let _flags = words.next().unwrap();
            let _value = words.next().unwrap();
            let _children = words.next().unwrap();
            let count = words.next().unwrap();
            let mut text = || {
                let length = words.next().unwrap() as usize;
                let bytes = words.by_ref().take(length.div_ceil(4));
                let mut bytes: Vec<u8> = bytes.flat_map(u32::to_le_bytes).collect();
                bytes.truncate(length);
                String::from_utf8(bytes).unwrap()
            };
            shown.push((kind, (0..count).map(|_| text()).collect()));
        }
        shown
    }

    fn texts(frame: &[u32]) -> Vec<String> {
        shown(frame)
            .into_iter()
            .flat_map(|(_, texts)| texts)
            .collect()
    }

    fn press(tree: i32, number: i32) -> crate::surface::Event {
        crate::surface::Event::Widget(crate::surface::Widget {
            tree,
            number,
            serial: 0,
            value: 0,
            text: String::new(),
        })
    }

    #[test]
    fn the_last_sensors_subscription_is_the_one_used() {
        use crate::surface::{Event, Surface};
        use std::sync::{Arc, Mutex};

        let program = include_bytes!("../../../../fixtures/android/sensors.agcb");
        let fake = Fake::new(None);
        let surface = Arc::new(Surface::new());
        assert!(surface.begin(0));
        surface.resize(400.0, 800.0, 800.0);
        surface.push(Event::Sensor(1, 1.0, 2.0, 3.0));
        surface.push(Event::Back);
        let log = Arc::new(Mutex::new(Vec::new()));
        let lines = Arc::clone(&log);
        let run_surface = Arc::clone(&surface);
        let phone = &fake;
        let result = std::thread::scope(|scope| {
            let running = scope.spawn(move || {
                crate::run::run(
                    program,
                    run_surface,
                    None,
                    None,
                    None,
                    None,
                    Some(phone),
                    Arc::new(move |line| lines.lock().unwrap().push(line.to_string())),
                )
            });
            while !running.is_finished() {
                let _ = surface.take();
                std::thread::yield_now();
            }
            running.join().unwrap()
        });
        assert_eq!(result, Ok(()));
        let said: Vec<String> = log.lock().unwrap().clone();
        assert_eq!(said, ["Msg.Last(Reading.Gyro(1.0, 2.0, 3.0))"]);
    }

    /// The fixture screen over the bridge: a sensor reading reaches the
    /// tree, Paste reads the fake clipboard through the command, and
    /// toggling the subscription off stops the readings.
    #[test]
    fn the_extras_screen_reads_sensors_and_the_clipboard() {
        use crate::surface::{Event, Surface, Taken};
        use std::sync::Arc;

        let fake = Fake::new(Some("from the phone"));
        let surface = Arc::new(Surface::new());
        assert!(surface.begin(0));
        surface.resize(400.0, 800.0, 800.0);
        let run_surface = Arc::clone(&surface);
        let fake_ref = &fake;
        let result = std::thread::scope(|scope| {
            let running = scope.spawn(move || {
                crate::run::run(
                    PROGRAM,
                    run_surface,
                    None,
                    None,
                    None,
                    None,
                    Some(fake_ref),
                    Arc::new(|_| {}),
                )
            });
            // Takes frames until one of their texts contains `needle`,
            // giving that frame; the program ending first is a failure.
            let until = |needle: &str| -> Vec<u32> {
                for _ in 0..1_000_000 {
                    match surface.take() {
                        Taken::Frame(frame) => {
                            if texts(&frame.words).iter().any(|text| text.contains(needle)) {
                                return frame.words.clone();
                            }
                        }
                        Taken::Ended => panic!("the program ended"),
                        Taken::Nothing => std::thread::yield_now(),
                    }
                }
                panic!("no frame with {needle:?}");
            };
            let button = |frame: &[u32], label: &str| -> i32 {
                shown(frame)
                    .iter()
                    .position(|(kind, texts)| *kind == 6 && texts == &[label.to_owned()])
                    .unwrap() as i32
            };

            let first = until("Phone extras");
            let version = first[1] as i32;
            let paste = button(&first, "Paste");
            let toggle = button(&first, "Sensors on");

            surface.push(Event::Sensor(0, 1.0, 2.0, 3.0));
            let _reading = until("accel 10 20 30");

            surface.push(press(version, paste));
            let pasted = until("clipboard: from the phone");

            surface.push(press(pasted[1] as i32, toggle));
            let off = until("Sensors off");
            let off_version = off[1] as i32;

            // A reading with the sensors off changes nothing: the next
            // tree (the vibration's `Done`) still shows the old one.
            surface.push(Event::Sensor(0, 9.0, 9.0, 9.0));
            surface.push(press(off_version, button(&off, "Vibrate")));
            let vibrated = until("accel 10 20 30");
            assert!(
                !texts(&vibrated)
                    .iter()
                    .any(|text| text.contains("accel 90")),
                "{:?}",
                texts(&vibrated)
            );

            // Toggling back on subscribes again, and readings come anew.
            surface.push(press(vibrated[1] as i32, button(&vibrated, "Sensors off")));
            let _on = until("Sensors on");
            surface.push(Event::Sensor(1, 0.5, 0.5, 0.5));
            let _gyro = until("gyro 5 5 5");

            surface.push(Event::Back);
            running.join().unwrap()
        });
        assert_eq!(result, Ok(()));
        let (opened, shared, copied, vibrations, switches, released) = fake.snapshot();
        assert!(opened.is_empty() && shared.is_empty() && copied.is_empty());
        assert_eq!(vibrations, [200]);
        assert_eq!(switches, [true, false, true]);
        assert!(released);
    }

    #[test]
    fn past_the_caps_nothing_reaches_the_phone() {
        offered(None, |_, fake, call| {
            let long = "x".repeat(MAX_TEXT + 1);
            for (key, args) in [
                ("Phone.open_url", text_arg("")),
                ("Phone.share_text", text_arg(&long)),
                ("Phone.clipboard_set", text_arg("a\0b")),
                ("Phone.vibrate", vec![HostValue::Int(-1)]),
                ("Phone.vibrate", vec![HostValue::Int(MAX_MS + 1)]),
            ] {
                assert!(call(key, args).is_err(), "{key} past its cap");
            }
            assert_eq!(
                fake.snapshot(),
                (vec![], vec![], vec![], vec![], vec![], false)
            );
        });
    }
}
