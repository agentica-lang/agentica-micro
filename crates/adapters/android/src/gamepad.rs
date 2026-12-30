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

/// What a controller reports: `AXIS_X`, `Y`, `Z`, `RZ`, `RX`, `RY`, `LTRIGGER`,
/// `RTRIGGER`, `BRAKE`, `GAS`, `HAT_X` and `HAT_Y` of Android's `MotionEvent`.
pub type Axes = [f32; 12];

/// Which of them a controller has.
#[derive(Clone, Copy)]
pub struct Has {
    /// `LTRIGGER`, `RTRIGGER`, `BRAKE` or `GAS`.
    pub triggers: bool,
    /// `RX` and `RY`.
    pub rx_ry: bool,
}

struct Pad {
    /// The number that Android gives it, another one each time it connects.
    device: i32,
    /// For one with no trigger by name: where its triggers are in Z, RZ, RX and
    /// RY, 0 or 2, and which of the four ever changed.
    triggers: Option<usize>,
    changed: [bool; 4],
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
            triggers: None,
            changed: [false; 4],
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

    /// An axis is 0.0 until its first change. A stick then starts near it, and a
    /// trigger near -1.0, where it rests. A stick thrown to its end may be taken
    /// for one. As its corner may read as two triggers at rest, those undo the
    /// guess only while the pair that was taken is near the centre, as a stick.
    fn find_triggers(&mut self, four: [f32; 4]) {
        for (changed, value) in self.changed.iter_mut().zip(four) {
            *changed |= value != 0.0;
        }
        let changed = |pair: usize| self.changed[pair] || self.changed[pair + 1];
        if let Some(taken) = self.triggers {
            let other = 2 - taken;
            let centred = four[taken].abs().max(four[taken + 1].abs()) <= 0.5;
            let at_rest = four[other].max(four[other + 1]) <= -0.99;
            if at_rest && centred && changed(taken) {
                self.triggers = Some(other);
            }
        } else if changed(0) || changed(2) {
            let low = |pair: usize| four[pair].min(four[pair + 1]);
            let first = if low(0) <= low(2) { 0 } else { 2 };
            self.triggers = Some(match low(first) < -0.5 {
                true => first,
                false if changed(2) => 0,
                false => 2,
            });
        }
    }

    fn moved(&mut self, axes: Axes, has: Has) {
        let inside = |value: f32| match value.is_finite() {
            true => value.clamp(-1.0, 1.0),
            false => 0.0,
        };
        let [x, y, z, rz, rx, ry, left, right, brake, gas, hat_x, hat_y] = axes.map(inside);
        let four = [z, rz, rx, ry];
        if !has.triggers && has.rx_ry {
            self.find_triggers(four);
        }
        let (stick, left, right) = match self.triggers {
            None => (0, left.max(brake).max(0.0), right.max(gas).max(0.0)),
            Some(triggers) => {
                // From -1.0, at rest, to 1.0.
                let pulled = |axis: usize| match self.changed[axis] && axes[2 + axis].is_finite() {
                    true => (four[axis] + 1.0) / 2.0,
                    false => 0.0,
                };
                (2 - triggers, pulled(triggers), pulled(triggers + 1))
            }
        };
        self.axes = [x, y, four[stick], four[stick + 1], left, right];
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
    /// Android repeats one that is held, also after `let_go`: that is no press.
    pub fn key(&mut self, device: i32, code: i32, down: bool, repeated: bool) -> bool {
        let Some(bit) = button(code) else {
            return false;
        };
        if !repeated && let Some(pad) = self.pad(device) {
            let keys = if down {
                pad.keys | bit
            } else {
                pad.keys & !bit
            };
            pad.change(keys, pad.analog);
        }
        true
    }

    pub fn moved(&mut self, device: i32, axes: Axes, has: Has) {
        if let Some(pad) = self.pad(device) {
            pad.moved(axes, has);
        }
    }

    pub fn let_go(&mut self) {
        for pad in self.places.iter_mut().flatten() {
            *pad = Pad {
                triggers: pad.triggers,
                changed: pad.changed,
                ..Pad::new(pad.device)
            };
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
    use super::*;
    use crate::run::tests::play_with;
    use crate::surface::Event;

    const PAD: i32 = 7;
    const A: i32 = 96;
    const B: i32 = 97;
    const KEY_LEFT: i32 = 21;
    const REST: Axes = [0.0; 12];
    const TRIGGERS: Has = Has {
        triggers: true,
        rx_ry: true,
    };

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
            assert!(pads.key(PAD, code, true, false), "{code}");
            assert_eq!(pads.buttons(0), value, "{code}");
            assert!(pads.key(PAD, code, false, false), "{code}");
            assert_eq!(pads.buttons(0), 0, "{code}");
        }
        // ENTER, a letter, the volume and BUTTON_MODE are none.
        let mut pads = one();
        assert_eq!(
            [66, 29, 24, 110].map(|code| pads.key(PAD, code, true, false)),
            [false; 4]
        );
        assert_eq!(pads.buttons(0), 0);
    }

    #[test]
    fn a_press_is_seen_once_however_short() {
        let mut pads = one();
        pads.key(PAD, A, true, false);
        pads.key(PAD, A, false, false);
        assert_eq!([0; 2].map(|_| pads.buttons(0)), [SOUTH, 0]);
        // Read while it is down, it is not told again once it is up.
        pads.key(PAD, A, true, false);
        assert_eq!([0; 2].map(|_| pads.buttons(0)), [SOUTH; 2]);
        pads.key(PAD, A, false, false);
        assert_eq!(pads.buttons(0), 0);
        // Android repeats a key that is held.
        pads.key(PAD, A, true, false);
        pads.key(PAD, B, true, false);
        pads.key(PAD, B, true, true);
        assert_eq!(pads.buttons(0), SOUTH | EAST);
        pads.key(PAD, A, false, false);
        assert_eq!(pads.buttons(0), EAST);
        // One that was read does not come again when another one changes.
        pads.key(PAD, A, true, false);
        pads.key(PAD, B, false, false);
        assert_eq!([0; 2].map(|_| pads.buttons(0)), [SOUTH; 2]);
        pads.key(PAD, B, true, false);
        pads.key(PAD, A, false, false);
        assert_eq!(pads.buttons(0), EAST);
        // The same for a press that comes as an axis.
        pads.moved(PAD, with(&[(11, -1.0)]), TRIGGERS);
        pads.moved(PAD, REST, TRIGGERS);
        assert_eq!([0; 2].map(|_| pads.buttons(0)), [EAST | UP, EAST]);
    }

    #[test]
    fn a_button_sent_as_a_key_and_as_an_axis_is_one() {
        let mut pads = one();
        pads.key(PAD, KEY_LEFT, true, false);
        assert_eq!(pads.buttons(0), LEFT);
        pads.moved(PAD, with(&[(10, -1.0)]), TRIGGERS);
        pads.key(PAD, KEY_LEFT, false, false);
        assert_eq!(pads.buttons(0), LEFT);
        pads.moved(PAD, REST, TRIGGERS);
        assert_eq!(pads.buttons(0), 0);

        // LTRIGGER or BRAKE, RTRIGGER or GAS, or both of a pair.
        for (axes, axis, bit) in [
            (&[6][..], 4, LEFT_TRIGGER),
            (&[8], 4, LEFT_TRIGGER),
            (&[6, 8], 4, LEFT_TRIGGER),
            (&[7], 5, RIGHT_TRIGGER),
            (&[9], 5, RIGHT_TRIGGER),
            (&[7, 9], 5, RIGHT_TRIGGER),
        ] {
            let mut pads = one();
            for (value, down) in [(0.4, 0), (0.6, bit), (0.4, bit), (0.2, 0)] {
                let changes: Vec<_> = axes.iter().map(|axis| (*axis, value)).collect();
                pads.moved(PAD, with(&changes), TRIGGERS);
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
            pads.moved(PAD, [given; 12], TRIGGERS);
            let axes = pads.places[0].as_ref().unwrap().axes;
            assert_eq!(axes[..4], [stick; 4], "{given}");
            assert_eq!(axes[4..], [trigger; 2], "{given}");
        }
    }

    /// Android has no table for some controllers: then one of the pairs Z, RZ and
    /// RX, RY is the triggers, and each axis is 0.0 until its first change. A row
    /// is one move after another: Z, RZ, RX, RY and the last four axes.
    #[test]
    fn a_controller_with_no_table_has_its_triggers_found() {
        // A trigger with 1024 steps, of which this one is given.
        let raw = |step: f32| step / 1023.0 * 2.0 - 1.0;
        let pull = |step: f32| step / 1023.0;
        let still = [0.0; 4];
        let mut rows = vec![
            // The stick first, then both triggers.
            vec![
                (still, still),
                ([0.0, 0.0, 0.1, 0.0], [0.1, 0.0, 0.0, 0.0]),
                ([0.0, 0.0, -1.0, 0.3], [-1.0, 0.3, 0.0, 0.0]),
                ([1.0, 0.0, 0.0, 0.3], [0.0, 0.3, 1.0, 0.0]),
                ([-1.0, 0.0, 0.5, 0.0], [0.5, 0.0, 0.0, 0.0]),
                ([-1.0, 0.0, 0.5, 0.0], [0.5, 0.0, 0.0, 0.0]),
                // Half way is not a trigger that never moved.
                ([0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 0.5, 1.0]),
                ([f32::NAN, -1.0, 0.0, 0.0], still),
            ],
            vec![([-1.0, 0.0, 0.02, 0.0], [0.02, 0.0, 0.0, 0.0])],
            // Both pairs are low, and the lower one is the triggers.
            vec![([-0.95, 0.0, -0.6, 0.0], [-0.6, 0.0, 0.025, 0.0])],
            // A stick in its corner is no pair of triggers at rest.
            vec![
                ([0.0, 0.0, 0.1, 0.0], [0.1, 0.0, 0.0, 0.0]),
                ([0.0, 0.0, -1.0, -1.0], [-1.0, -1.0, 0.0, 0.0]),
                ([0.0, 0.0, 0.01, 0.01], [0.01, 0.01, 0.0, 0.0]),
                ([0.0, -1.0, -1.0, -1.0], [-1.0, -1.0, 0.0, 0.0]),
                ([0.0, -1.0, 0.01, 0.01], [0.01, 0.01, 0.0, 0.0]),
            ],
            // A stick thrown to its end is taken for a trigger, until both of
            // those are at rest and it is back.
            vec![
                ([0.0, 0.0, -0.8, 0.0], [0.0, 0.0, 0.1, 0.0]),
                ([-1.0, 0.0, -0.8, 0.0], [-1.0, 0.0, 0.1, 0.0]),
                ([-1.0, -1.0, -0.8, 0.0], [-1.0, -1.0, 0.1, 0.0]),
                ([-1.0, -1.0, 0.1, 0.0], [0.1, 0.0, 0.0, 0.0]),
                ([-1.0, 1.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]),
            ],
        ];
        // One trigger alone, and then the stick.
        for right in [0, 1] {
            let mut moves = Vec::new();
            for step in [40.0, 400.0, 1023.0, 400.0, 0.0] {
                let (mut given, mut want) = (still, still);
                given[right] = raw(step);
                want[2 + right] = pull(step);
                moves.push((given, want));
            }
            let mut given = [0.0, 0.0, 1.0, -0.25];
            given[right] = -1.0;
            moves.push((given, [1.0, -0.25, 0.0, 0.0]));
            rows.push(moves);
        }
        // The same with the two pairs in the other order.
        for row in rows.clone() {
            let turned = |([z, rz, rx, ry], want): ([f32; 4], [f32; 4])| ([rx, ry, z, rz], want);
            rows.push(row.into_iter().map(turned).collect());
        }
        let found = Has {
            triggers: false,
            rx_ry: true,
        };
        let mut rows: Vec<_> = rows.into_iter().map(|row| (found, row)).collect();
        let low = [-1.0, -1.0, 0.0, 0.0];
        rows.push((TRIGGERS, vec![([-1.0; 4], low)]));
        let no_rx = Has {
            triggers: false,
            rx_ry: false,
        };
        rows.push((no_rx, vec![(low, low)]));

        for (has, moves) in rows {
            let mut pads = one();
            for ([z, rz, rx, ry], want) in &moves {
                let given = [(2, *z), (3, *rz), (4, *rx), (5, *ry)];
                pads.moved(PAD, with(&given), has);
                let axes = &pads.places[0].as_ref().unwrap().axes[2..];
                let near = axes.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-5);
                assert!(near, "{given:?} of {moves:?} is {axes:?}, not {want:?}");
                // The app was hidden: it is still the same controller.
                pads.let_go();
            }
        }
    }

    #[test]
    fn a_controller_keeps_its_place_and_a_fifth_one_waits() {
        let mut pads = Pads::new();
        pads.connect(&[3, 5]);
        pads.connect(&[3, 5, 8, 9, 11]);
        assert_eq!(devices(&pads), [Some(3), Some(5), Some(8), Some(9)]);
        // Its buttons are not for others to hear, though it has no place.
        assert!(pads.key(11, A, true, false));
        assert_eq!([0, 1, 2, 3].map(|place| pads.buttons(place)), [0; 4]);

        pads.key(5, A, true, false);
        pads.moved(5, with(&[(0, 1.0)]), TRIGGERS);
        pads.connect(&[3, 8, 9, 11]);
        assert_eq!(devices(&pads), [Some(3), Some(11), Some(8), Some(9)]);
        assert_eq!(pads.buttons(1), 0);
        assert_eq!(pads.places[1].as_ref().unwrap().axes, [0.0; 6]);
        // What comes late from the one that went away is for nobody.
        pads.key(5, A, true, false);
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
                pads.key(PAD, A, true, false);
                pads.moved(PAD, with(&[(0, 1.0), (10, 1.0)]), TRIGGERS);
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
        assert!(surface.pads(|pads| pads.key(PAD, A, true, true)));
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
                pads.key(PAD, 109, true, false);
                pads.key(PAD, 109, false, false);
                pads.moved(PAD, with(&[(3, -0.5), (9, 1.0)]), TRIGGERS);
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
}
