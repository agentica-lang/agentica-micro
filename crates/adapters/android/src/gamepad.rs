//! The `Gamepad` host module (`boards/android/gamepad.agc`), and what the game
//! controllers do. The UI thread writes it and the program reads it, both under
//! the lock of `surface`. `Gamepads.java` passes on what Android says, with its
//! numbers.

use micro_ports::{HostCall, HostFunction, HostRegistry, HostReturn, HostType, HostValue};

use crate::surface::Surface;

const PLACES: usize = 4;

const SOUTH: u32 = 1;
const EAST: u32 = 1 << 1;
const WEST: u32 = 1 << 2;
const NORTH: u32 = 1 << 3;
const LEFT_SHOULDER: u32 = 1 << 4;
const RIGHT_SHOULDER: u32 = 1 << 5;
const LEFT_TRIGGER: u32 = 1 << 6;
const RIGHT_TRIGGER: u32 = 1 << 7;
const SELECT: u32 = 1 << 8;
const START: u32 = 1 << 9;
const LEFT_STICK: u32 = 1 << 10;
const RIGHT_STICK: u32 = 1 << 11;
const UP: u32 = 1 << 12;
const DOWN: u32 = 1 << 13;
const LEFT: u32 = 1 << 14;
const RIGHT: u32 = 1 << 15;

/// The button of a `KEYCODE_` of Android's `KeyEvent`.
fn button(code: i32) -> Option<u32> {
    Some(match code {
        96 => SOUTH,          // BUTTON_A
        97 => EAST,           // BUTTON_B
        99 => WEST,           // BUTTON_X
        100 => NORTH,         // BUTTON_Y
        102 => LEFT_SHOULDER, // BUTTON_L1
        103 => RIGHT_SHOULDER,
        104 => LEFT_TRIGGER, // BUTTON_L2
        105 => RIGHT_TRIGGER,
        109 | 4 => SELECT, // BUTTON_SELECT, BACK
        108 | 82 => START, // BUTTON_START, MENU
        106 => LEFT_STICK, // BUTTON_THUMBL
        107 => RIGHT_STICK,
        19 => UP, // DPAD_UP
        20 => DOWN,
        21 => LEFT,
        22 => RIGHT,
        _ => return None,
    })
}

/// What a controller reports: `AXIS_X`, `Y`, `Z`, `RZ`, `LTRIGGER`, `RTRIGGER`,
/// `BRAKE`, `GAS`, `HAT_X` and `HAT_Y` of Android's `MotionEvent`.
pub type Axes = [f32; 10];

struct Pad {
    /// The number that Android gives it, another one each time it connects.
    device: i32,
    /// Down as keys, and as axes: a controller may send both for one button.
    keys: u32,
    analog: u32,
    /// Went down since the last read.
    pressed: u32,
    axes: [f32; 6],
}

impl Pad {
    const fn new(device: i32) -> Self {
        Self {
            device,
            keys: 0,
            analog: 0,
            pressed: 0,
            axes: [0.0; 6],
        }
    }

    fn down(&self) -> u32 {
        self.keys | self.analog
    }

    fn change(&mut self, keys: u32, analog: u32) {
        self.pressed |= (keys | analog) & !self.down();
        self.keys = keys;
        self.analog = analog;
    }

    fn moved(&mut self, axes: Axes) {
        let inside = |value: f32| match value.is_finite() {
            true => value.clamp(-1.0, 1.0),
            false => 0.0,
        };
        let [x, y, z, rz, left, right, brake, gas, hat_x, hat_y] = axes.map(inside);
        let left = left.max(brake).max(0.0);
        let right = right.max(gas).max(0.0);
        self.axes = [x, y, z, rz, left, right];
        let mut analog = 0;
        for (value, bit) in [
            (left, LEFT_TRIGGER),
            (right, RIGHT_TRIGGER),
            (-hat_y, UP),
            (hat_y, DOWN),
            (-hat_x, LEFT),
            (hat_x, RIGHT),
        ] {
            // Less lets go, so a trigger held near the middle is one press.
            let least = if self.analog & bit == 0 { 0.5 } else { 0.25 };
            if value >= least {
                analog |= bit;
            }
        }
        self.change(self.keys, analog);
    }
}

pub struct Pads {
    places: [Option<Pad>; PLACES],
}

impl Pads {
    pub const fn new() -> Self {
        Self {
            places: [const { None }; PLACES],
        }
    }

    /// Takes the controllers that are connected now.
    pub fn connect(&mut self, devices: &[i32]) {
        for place in &mut self.places {
            place.take_if(|pad| !devices.contains(&pad.device));
        }
        for device in devices {
            if self.pad(*device).is_none()
                && let Some(free) = self.places.iter_mut().find(|place| place.is_none())
            {
                *free = Some(Pad::new(*device));
            }
        }
    }

    fn pad(&mut self, device: i32) -> Option<&mut Pad> {
        let mut pads = self.places.iter_mut().flatten();
        pads.find(|pad| pad.device == device)
    }

    /// Whether the key is a button of a controller, also of one with no place.
    pub fn key(&mut self, device: i32, code: i32, down: bool) -> bool {
        let Some(bit) = button(code) else {
            return false;
        };
        if let Some(pad) = self.pad(device) {
            let keys = if down {
                pad.keys | bit
            } else {
                pad.keys & !bit
            };
            pad.change(keys, pad.analog);
        }
        true
    }

    pub fn moved(&mut self, device: i32, axes: Axes) {
        if let Some(pad) = self.pad(device) {
            pad.moved(axes);
        }
    }

    pub fn let_go(&mut self) {
        for pad in self.places.iter_mut().flatten() {
            *pad = Pad::new(pad.device);
        }
    }

    /// The buttons that are down or were pressed since the last call.
    fn buttons(&mut self, place: usize) -> u32 {
        self.places[place]
            .as_mut()
            .map_or(0, |pad| std::mem::take(&mut pad.pressed) | pad.down())
    }
}

const ARGUMENTS: &str = "unexpected arguments";
const BAD_PLACE: &str = "a place of a controller is 0 to 3";
const BAD_AXIS: &str = "an axis is 0 to 5";
const NO_GAMEPAD: &str = "only the first VM has Gamepad";

fn index(number: i64, below: usize, bad: &'static str) -> Result<usize, &'static str> {
    let index = usize::try_from(number).ok();
    index.filter(|index| *index < below).ok_or(bad)
}

/// Runs `body` with the registry of the module. With no `surface`, as in a
/// child VM, its calls fail.
pub fn with_gamepad<R>(surface: Option<&Surface>, body: impl FnOnce(HostRegistry<'_>) -> R) -> R {
    use HostType::{Bool, Float, Int};
    let read = |place: i64, op: &dyn Fn(&mut Pads, usize) -> HostValue| {
        let surface = surface.ok_or(NO_GAMEPAD)?;
        let place = index(place, PLACES, BAD_PLACE)?;
        Ok(HostCall::Done(surface.pads(|pads| op(pads, place))))
    };
    let connected = |args: Vec<HostValue>| match args[..] {
        [HostValue::Int(place)] => read(place, &|pads, place| {
            HostValue::Bool(pads.places[place].is_some())
        }),
        _ => Err(ARGUMENTS),
    };
    let buttons = |args: Vec<HostValue>| match args[..] {
        [HostValue::Int(place)] => read(place, &|pads, place| {
            HostValue::Int(pads.buttons(place).into())
        }),
        _ => Err(ARGUMENTS),
    };
    let axis = |args: Vec<HostValue>| match args[..] {
        [HostValue::Int(place), HostValue::Int(axis)] => {
            let axis = index(axis, 6, BAD_AXIS)?;
            read(place, &|pads, place| {
                let pad = pads.places[place].as_ref();
                HostValue::Float(pad.map_or(0.0, |pad| pad.axes[axis].into()))
            })
        }
        _ => Err(ARGUMENTS),
    };
    let functions = [
        HostFunction {
            key: "Gamepad.connected",
            params: &[Int],
            returns: HostReturn::Value(Bool),
            call: &connected,
        },
        HostFunction {
            key: "Gamepad.buttons",
            params: &[Int],
            returns: HostReturn::Value(Int),
            call: &buttons,
        },
        HostFunction {
            key: "Gamepad.axis",
            params: &[Int, Int],
            returns: HostReturn::Value(Float),
            call: &axis,
        },
    ];
    body(HostRegistry::new(&functions))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;
    use crate::run::tests::play_with;
    use crate::surface::Event;

    const PAD: i32 = 7;
    const A: i32 = 96;
    const B: i32 = 97;
    const KEY_LEFT: i32 = 21;
    const REST: Axes = [0.0; 10];

    fn one() -> Pads {
        let mut pads = Pads::new();
        pads.connect(&[PAD]);
        pads
    }

    fn with(changes: &[(usize, f32)]) -> Axes {
        let mut axes = REST;
        for (axis, value) in changes {
            axes[*axis] = *value;
        }
        axes
    }

    fn devices(pads: &Pads) -> [Option<i32>; PLACES] {
        [0, 1, 2, 3].map(|place: usize| pads.places[place].as_ref().map(|pad| pad.device))
    }

    /// The values are those that `gamepad.agc` gives.
    #[test]
    fn each_key_is_its_button() {
        for (code, value) in [
            (96, 1),
            (97, 2),
            (99, 4),
            (100, 8),
            (102, 16),
            (103, 32),
            (104, 64),
            (105, 128),
            (109, 256),
            (4, 256),
            (108, 512),
            (82, 512),
            (106, 1024),
            (107, 2048),
            (19, 4096),
            (20, 8192),
            (21, 16_384),
            (22, 32_768),
        ] {
            let mut pads = one();
            assert!(pads.key(PAD, code, true), "{code}");
            assert_eq!(pads.buttons(0), value, "{code}");
            assert!(pads.key(PAD, code, false), "{code}");
            assert_eq!(pads.buttons(0), 0, "{code}");
        }
        // ENTER, a letter, the volume and BUTTON_MODE are none.
        let mut pads = one();
        assert_eq!(
            [66, 29, 24, 110].map(|code| pads.key(PAD, code, true)),
            [false; 4]
        );
        assert_eq!(pads.buttons(0), 0);
    }

    #[test]
    fn a_press_is_seen_once_however_short() {
        let mut pads = one();
        pads.key(PAD, A, true);
        pads.key(PAD, A, false);
        assert_eq!([0; 2].map(|_| pads.buttons(0)), [SOUTH, 0]);
        // Read while it is down, it is not told again once it is up.
        pads.key(PAD, A, true);
        assert_eq!([0; 2].map(|_| pads.buttons(0)), [SOUTH; 2]);
        pads.key(PAD, A, false);
        assert_eq!(pads.buttons(0), 0);
        // Android repeats a key that is held.
        pads.key(PAD, A, true);
        pads.key(PAD, B, true);
        pads.key(PAD, B, true);
        assert_eq!(pads.buttons(0), SOUTH | EAST);
        pads.key(PAD, A, false);
        assert_eq!(pads.buttons(0), EAST);
        // One that was read does not come again when another one changes.
        pads.key(PAD, A, true);
        pads.key(PAD, B, false);
        assert_eq!([0; 2].map(|_| pads.buttons(0)), [SOUTH; 2]);
        pads.key(PAD, B, true);
        pads.key(PAD, A, false);
        assert_eq!(pads.buttons(0), EAST);
        // The same for a press that comes as an axis.
        pads.moved(PAD, with(&[(9, -1.0)]));
        pads.moved(PAD, REST);
        assert_eq!([0; 2].map(|_| pads.buttons(0)), [EAST | UP, EAST]);
    }

    #[test]
    fn a_button_sent_as_a_key_and_as_an_axis_is_one() {
        let mut pads = one();
        pads.key(PAD, KEY_LEFT, true);
        assert_eq!(pads.buttons(0), LEFT);
        pads.moved(PAD, with(&[(8, -1.0)]));
        pads.key(PAD, KEY_LEFT, false);
        assert_eq!(pads.buttons(0), LEFT);
        pads.moved(PAD, REST);
        assert_eq!(pads.buttons(0), 0);

        // LTRIGGER or BRAKE, RTRIGGER or GAS, or both of a pair.
        for (axes, axis, bit) in [
            (&[4][..], 4, LEFT_TRIGGER),
            (&[6], 4, LEFT_TRIGGER),
            (&[4, 6], 4, LEFT_TRIGGER),
            (&[5], 5, RIGHT_TRIGGER),
            (&[7], 5, RIGHT_TRIGGER),
            (&[5, 7], 5, RIGHT_TRIGGER),
        ] {
            let mut pads = one();
            for (value, down) in [(0.4, 0), (0.6, bit), (0.4, bit), (0.2, 0)] {
                let changes: Vec<_> = axes.iter().map(|axis| (*axis, value)).collect();
                pads.moved(PAD, with(&changes));
                assert_eq!(pads.places[0].as_ref().unwrap().axes[axis], value);
                assert_eq!(pads.buttons(0), down, "{axes:?} at {value}");
            }
        }
    }

    #[test]
    fn an_axis_stays_in_its_range() {
        for (given, stick, trigger) in [
            (0.03, 0.03, 0.03),
            (-0.5, -0.5, 0.0),
            (1.5, 1.0, 1.0),
            (-7.0, -1.0, 0.0),
            (f32::NAN, 0.0, 0.0),
            (f32::INFINITY, 0.0, 0.0),
            (f32::NEG_INFINITY, 0.0, 0.0),
        ] {
            let mut pads = one();
            pads.moved(PAD, [given; 10]);
            let axes = pads.places[0].as_ref().unwrap().axes;
            assert_eq!(axes[..4], [stick; 4], "{given}");
            assert_eq!(axes[4..], [trigger; 2], "{given}");
        }
    }

    #[test]
    fn a_controller_keeps_its_place_and_a_fifth_one_waits() {
        let mut pads = Pads::new();
        pads.connect(&[3, 5]);
        pads.connect(&[3, 5, 8, 9, 11]);
        assert_eq!(devices(&pads), [Some(3), Some(5), Some(8), Some(9)]);
        // Its buttons are not for others to hear, though it has no place.
        assert!(pads.key(11, A, true));
        assert_eq!([0, 1, 2, 3].map(|place| pads.buttons(place)), [0; 4]);

        pads.key(5, A, true);
        pads.moved(5, with(&[(0, 1.0)]));
        pads.connect(&[3, 8, 9, 11]);
        assert_eq!(devices(&pads), [Some(3), Some(11), Some(8), Some(9)]);
        assert_eq!(pads.buttons(1), 0);
        assert_eq!(pads.places[1].as_ref().unwrap().axes, [0.0; 6]);
        // What comes late from the one that went away is for nobody.
        pads.key(5, A, true);
        assert_eq!(pads.buttons(1), 0);

        pads.connect(&[]);
        assert_eq!(devices(&pads), [None; 4]);
        assert_eq!(pads.buttons(1), 0);
    }

    #[test]
    fn a_hidden_app_lets_all_go() {
        let surface = Surface::new();
        let read = || {
            surface.pads(|pads| {
                let axes = pads.places[0].as_ref().unwrap().axes;
                (pads.buttons(0), axes)
            })
        };
        let hold = || {
            surface.pads(|pads| {
                pads.key(PAD, A, true);
                pads.moved(PAD, with(&[(0, 1.0), (8, 1.0)]));
            });
        };
        let nothing = (0, [0.0; 6]);
        surface.pads(|pads| pads.connect(&[PAD]));
        hold();
        surface.pause(true);
        hold();
        surface.pause(false);
        assert_eq!(read(), nothing);
        hold();
        assert_eq!(read().0, SOUTH | RIGHT);
        // The focus went to another window, or another program starts.
        surface.pads(Pads::let_go);
        assert_eq!(read(), nothing);
        hold();
        assert!(surface.begin(1));
        assert_eq!(read(), nothing);
    }

    #[test]
    fn other_numbers_are_refused() {
        let surface = Surface::new();
        let call = |surface, key: &str, args: &[i64]| {
            with_gamepad(surface, |registry| {
                let mut functions = registry.functions().iter();
                let function = functions.find(|function| function.key == key).unwrap();
                (function.call)(args.iter().copied().map(HostValue::Int).collect())
            })
        };
        let bad = [-1, 4, i64::MIN, i64::MAX];
        for number in bad {
            for (key, args, why) in [
                ("Gamepad.connected", &[number][..], BAD_PLACE),
                ("Gamepad.buttons", &[number], BAD_PLACE),
                ("Gamepad.axis", &[number, 0], BAD_PLACE),
            ] {
                assert_eq!(call(Some(&surface), key, args), Err(why), "{args:?}");
            }
        }
        for number in [-1, 6, i64::MIN, i64::MAX] {
            let got = call(Some(&surface), "Gamepad.axis", &[0, number]);
            assert_eq!(got, Err(BAD_AXIS), "{number}");
        }
        for (key, args, empty) in [
            ("Gamepad.connected", &[3][..], HostValue::Bool(false)),
            ("Gamepad.buttons", &[3], HostValue::Int(0)),
            ("Gamepad.axis", &[3, 5], HostValue::Float(0.0)),
        ] {
            assert_eq!(call(Some(&surface), key, args), Ok(HostCall::Done(empty)));
            assert_eq!(call(None, key, args), Err(NO_GAMEPAD));
        }
    }

    #[test]
    fn a_program_reads_a_controller() {
        const PROGRAM: &[u8] = include_bytes!("../../../../fixtures/android/gamepad.agcb");
        let (result, (), log) = play_with(PROGRAM, |surface, lines| {
            let look = |axis: f32| {
                surface.push(Event::Down(1, axis, 0.0));
                lines.recv().unwrap();
            };
            look(0.0);
            surface.pads(|pads| {
                pads.connect(&[3, PAD]);
                pads.key(PAD, 109, true);
                pads.key(PAD, 109, false);
                pads.moved(PAD, with(&[(3, -0.5), (7, 1.0)]));
            });
            look(3.0);
            look(5.0);
            surface.push(Event::Back);
        });
        assert_eq!(result, Ok(()));
        assert_eq!(log, ["false 0 0.0", "true 384 -0.5", "true 128 1.0"]);

        for (pad, axis) in [(4, 0.0), (0, 6.0)] {
            let (result, (), _) = play_with(PROGRAM, |surface, _| {
                surface.push(Event::Down(pad, axis, 0.0));
            });
            let failure = result.unwrap_err();
            assert!(failure.contains("RUNTIME-HOST"), "{failure}");
        }
    }

    /// The UI thread taps while the program reads: no tap is lost or told twice.
    #[test]
    fn each_tap_is_read_once_while_another_thread_writes() {
        const TAPS: u32 = 2000;
        let surface = Surface::new();
        surface.pads(|pads| pads.connect(&[PAD]));
        let seen = AtomicU32::new(0);
        std::thread::scope(|scope| {
            let taps = scope.spawn(|| {
                for tap in 0..TAPS {
                    while seen.load(Ordering::SeqCst) < tap {
                        std::thread::yield_now();
                    }
                    surface.pads(|pads| {
                        pads.key(PAD, A, true);
                        pads.key(PAD, A, false);
                    });
                    surface.pads(|pads| pads.moved(PAD, with(&[(0, 1.0)])));
                }
            });
            let mut last = false;
            while !last {
                last = taps.is_finished();
                if surface.pads(|pads| pads.buttons(0)) & SOUTH != 0 {
                    seen.fetch_add(1, Ordering::SeqCst);
                }
            }
        });
        assert_eq!(seen.into_inner(), TAPS);
    }
}
