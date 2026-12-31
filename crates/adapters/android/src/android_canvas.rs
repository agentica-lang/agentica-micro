//! The host module `AndroidCanvas` (`canvas-android/src/canvas.agc`), beside
//! `Canvas` on the same `Surface`: a tree of widgets in place of shapes, the
//! keyboard, and the change of painter.

use std::cell::{Cell, RefCell};

use micro_canvas::canvas::{self, Call, Canvas, Other, Over, Pictures};
use micro_canvas::frame::{TREE, string};
use micro_hosted::heap;
use micro_ports::{
    Clock, HostCall, HostFunction, HostNode, HostRegistry, HostReturn, HostType, HostValue,
};

use crate::run::with_merged;
use crate::surface::Surface;
use crate::tree::Tree;

const ARGUMENTS: &str = "unexpected arguments";
const ONLY_WIDGETS: &str = "a tree takes widgets and no shapes";
const NO_TREE: &str = "a widget needs a tree: call `tree` first";
const NO_LAST: &str = "the last frame was no tree";
const NOT_WHOLE: &str = "the tree lacks some of its widgets";
const NO_SCREEN: &str = "only the first VM has the screen";

pub struct AndroidCanvas<'a> {
    pub canvas: Canvas<'a, Surface>,
    surface: &'a Surface,
    state: RefCell<State>,
    had_vulkan: Cell<bool>,
}

#[derive(Default)]
struct State {
    tree: Tree,
    /// The version of the last tree; a run has each one once.
    version: i32,
    /// The last value that the run answered.
    heard: i32,
}

type Handler<'a> = &'a dyn Fn(Vec<HostValue>) -> Call;

fn functions<'a>(calls: [Handler<'a>; 5]) -> [HostFunction<'a>; 5] {
    use HostType::{Bool, Int, String, Void};
    let function = |key, params, returns, call| HostFunction {
        key,
        params,
        returns: HostReturn::Value(returns),
        call,
    };
    [
        function("AndroidCanvas.tree", &[Int], Int, calls[0]),
        function("AndroidCanvas.same_tree", &[Int], Int, calls[1]),
        function(
            "AndroidCanvas.widget",
            &[Int, Int, Int, Int, HostType::List(&String)],
            Void,
            calls[2],
        ),
        function("AndroidCanvas.keyboard", &[Bool], Void, calls[3]),
        function("AndroidCanvas.vulkan", &[Bool], Bool, calls[4]),
    ]
}

/// Runs `body` with a registry of both modules whose calls all fail, for child
/// VMs.
pub fn without_screen<R>(body: impl FnOnce(HostRegistry<'_>) -> R) -> R {
    let functions = functions([&|_| Err(NO_SCREEN); 5]);
    canvas::without_screen(|canvas| with_merged(canvas, HostRegistry::new(&functions), body))
}

impl<'a> AndroidCanvas<'a> {
    pub fn new(
        surface: &'a Surface,
        clock: &'a dyn Clock,
        pictures: Option<&'a dyn Pictures>,
    ) -> Self {
        Self {
            canvas: Canvas::new(surface, clock, pictures),
            surface,
            state: RefCell::default(),
            had_vulkan: Cell::default(),
        }
    }

    /// `words` are those of the widgets that `tree` has already.
    fn start_tree(&self, args: &[HostValue], tree: Tree, words: &[u32]) -> Call {
        let [HostValue::Int(heard)] = args else {
            return Err(ARGUMENTS);
        };
        let mut state = self.state.borrow_mut();
        let heard = state.heard.max(*heard as i32);
        let version = state.version.wrapping_add(1);
        let other = Other {
            shape: ONLY_WIDGETS,
            present: (!tree.is_whole()).then_some(NOT_WHOLE),
        };
        let start = [TREE, version as u32, heard as u32];
        self.canvas.start_other(other, &[&start, words])?;
        *state = State {
            tree,
            version,
            heard,
        };
        Ok(HostCall::Done(HostValue::Int(version.into())))
    }

    fn same_tree(&self, args: &[HostValue]) -> Call {
        let last = self.surface.last();
        match last.as_ref().map(|frame| frame.words.as_slice()) {
            Some([TREE, _, _, words @ ..]) => self.start_tree(args, Tree::whole(), words),
            _ => Err(NO_LAST),
        }
    }

    /// Four numbers, how many texts, and those: the limits of `Tree` keep it under
    /// `MAX_WORDS`.
    fn widget(&self, args: &[HostValue]) -> Call {
        use HostValue::{Compound, Int, String};
        let [numbers @ .., Compound(texts)] = args else {
            return Err(ARGUMENTS);
        };
        let [Int(kind), Int(flags), Int(value), Int(children)] = numbers else {
            return Err(ARGUMENTS);
        };
        let texts = texts.nodes().iter().filter_map(|node| match node {
            HostNode::Scalar(String(text)) => Some(text.as_str()),
            _ => None,
        });
        let tree = &mut self.state.borrow_mut().tree;
        let added = self.canvas.other(|other, words| {
            tree.add(*kind, *children, texts.clone())?;
            words.extend([kind, flags, value, children].map(|number| *number as u32));
            words.push(texts.clone().count() as u32);
            texts.for_each(|text| string(words, text));
            if tree.is_whole() {
                other.present = None;
            }
            Ok(HostCall::Done(HostValue::Void))
        });
        added.unwrap_or(Err(NO_TREE))
    }

    fn keyboard(&self, args: &[HostValue]) -> Call {
        let [HostValue::Bool(open)] = args else {
            return Err(ARGUMENTS);
        };
        self.surface.ask_keyboard(*open);
        Ok(HostCall::Done(HostValue::Void))
    }

    /// The renderer must not meet a frame drawn before the program asked for
    /// it, such as one that only the Java painter draws.
    fn vulkan(&self, args: &[HostValue]) -> Call {
        let [HostValue::Bool(on)] = args else {
            return Err(ARGUMENTS);
        };
        if *on && let Some(parked) = self.canvas.when_idle() {
            return Ok(parked);
        }
        self.canvas.take_back();
        Ok(HostCall::Done(self.turn_vulkan(*on)))
    }

    fn turn_vulkan(&self, on: bool) -> HostValue {
        let on = crate::vulkan::set_enabled(on);
        self.had_vulkan.set(self.had_vulkan.get() || on);
        HostValue::Bool(on)
    }

    /// Whether `vulkan` was on at any time of this run.
    pub fn had_vulkan(&self) -> bool {
        self.had_vulkan.get()
    }

    /// The ticket of a parked call that is over, and what it returns.
    pub fn over(&self) -> Option<(u64, Result<HostValue, &'static str>)> {
        Some(match self.canvas.over()? {
            Over::Done(ticket) => (ticket, Ok(HostValue::Void)),
            Over::Loaded { ticket, outcome } => (ticket, outcome),
            Over::Idle { ticket, taken_back } => {
                let value = if taken_back {
                    HostValue::Bool(false)
                } else {
                    self.turn_vulkan(true)
                };
                (ticket, Ok(value))
            }
        })
    }

    /// Runs `body` with the registry of both modules; the VM that uses it
    /// lives inside `body`.
    pub fn with_functions<R>(&self, body: impl FnOnce(HostRegistry<'_>) -> R) -> R {
        let calls: [Handler<'_>; 5] = [
            &|args| heap::host_io(|| self.start_tree(&args, Tree::default(), &[])),
            &|args| heap::host_io(|| self.same_tree(&args)),
            &|args| heap::host_io(|| self.widget(&args)),
            &|args| self.keyboard(&args),
            &|args| heap::host_io(|| self.vulkan(&args)),
        ];
        let functions = functions(calls);
        self.canvas
            .with_functions(|canvas| with_merged(canvas, HostRegistry::new(&functions), body))
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::sync::Arc;

    use micro_canvas::frame::{CLEAR, SPRITE};

    use super::*;
    use crate::surface::Taken;

    /// The bridge in memory: a white picture of the size `packed`.
    struct Fake {
        packed: i32,
        bounds_calls: Cell<i32>,
        pixels_calls: Cell<i32>,
    }

    impl Fake {
        fn new(packed: i32) -> Self {
            Self {
                packed,
                bounds_calls: Cell::new(0),
                pixels_calls: Cell::new(0),
            }
        }
    }

    impl Pictures for Fake {
        fn bounds(&self, _name: &str) -> i32 {
            self.bounds_calls.set(self.bounds_calls.get() + 1);
            self.packed
        }

        fn pixels(&self, _name: &str, out: &mut [u32]) -> i32 {
            self.pixels_calls.set(self.pixels_calls.get() + 1);
            out.fill(0xFFFF_FFFF);
            out.len() as i32
        }
    }

    #[test]
    fn a_tree_takes_no_shapes() {
        let (surface, clock) = (Surface::new(), micro_hosted::StdClock::new());
        let canvas = AndroidCanvas::new(&surface, &clock, None);
        canvas.with_functions(|registry| {
            let mut all = registry.functions().iter();
            let tree = all.find(|function| function.key == "AndroidCanvas.tree");
            (tree.unwrap().call)(vec![HostValue::Int(0)]).unwrap();
        });
        assert_eq!(canvas.canvas.can_draw(), Err(ONLY_WIDGETS));
    }

    /// The committed fixture (`fixtures/android/tiles.agc` over
    /// `assets/tiles.png`, 64x48) runs over the bridge: the atlas is
    /// loaded once and its ten filled cells draw as sprites.
    #[test]
    fn the_tiles_fixture_runs_over_the_bridge() {
        use std::sync::Mutex;

        let fake = Fake::new((64 << 12) | 48);
        let surface = Arc::new(Surface::new());
        assert!(surface.begin(0));
        surface.resize(400.0, 800.0, 800.0);
        let log = Arc::new(Mutex::new(Vec::new()));
        let words = Arc::new(Mutex::new(Vec::new()));
        let (result, _) = std::thread::scope(|scope| {
            let ui_surface = Arc::clone(&surface);
            let words_out = Arc::clone(&words);
            let ui = scope.spawn(move || {
                loop {
                    match ui_surface.take() {
                        Taken::Frame(frame) => {
                            words_out
                                .lock()
                                .unwrap()
                                .extend(frame.words.iter().copied());
                        }
                        Taken::Ended => break,
                        Taken::Nothing => std::thread::yield_now(),
                    }
                }
            });
            let out = Arc::clone(&log);
            let result = crate::run::run(
                include_bytes!("../../../../fixtures/android/tiles.agcb"),
                Arc::clone(&surface),
                None,
                None,
                None,
                Some(&fake as &dyn Pictures),
                None,
                Arc::new(move |line| out.lock().unwrap().push(line.to_string())),
            );
            surface.end();
            (result, ui.join().unwrap())
        });
        assert_eq!(result, Ok(()));
        assert_eq!(*log.lock().unwrap(), ["tiles ok"]);
        assert_eq!(fake.bounds_calls.get(), 1);
        assert_eq!(fake.pixels_calls.get(), 1);
        let words = words.lock().unwrap();
        assert_eq!(words.len(), 2 + 10 * 14);
        assert_eq!(words[0], CLEAR);
        for cell in 0..10 {
            assert_eq!(words[2 + cell * 14], SPRITE, "cell {cell}");
            assert_eq!(words[2 + cell * 14 + 1], 0, "cell {cell} image");
            assert_eq!(words[2 + cell * 14 + 2], 64, "cell {cell} columns");
            assert_eq!(words[2 + cell * 14 + 3], 48, "cell {cell} rows");
        }
    }

    /// The screen takes each frame before the program draws the next one, so
    /// `present` never has to wait for it. The pictures would be past the
    /// limit at the seventeenth frame if the turn went on.
    #[test]
    fn each_present_ends_a_turn() {
        use std::sync::mpsc::channel;

        let fake = Fake::new((512 << 12) | 512);
        let surface = Arc::new(Surface::new());
        assert!(surface.begin(0));
        surface.resize(400.0, 800.0, 800.0);
        let screen = Arc::clone(&surface);
        let (lines, said) = channel();
        let result = crate::run::run(
            include_bytes!("../../../../fixtures/android/turns.agcb"),
            Arc::clone(&surface),
            None,
            None,
            None,
            Some(&fake as &dyn Pictures),
            None,
            Arc::new(move |line| {
                screen.take();
                let _ = lines.send(line.to_string());
            }),
        );
        let said: Vec<_> = said.iter().collect();
        assert_eq!((result, said.len()), (Ok(()), 41));
        assert!(said[..2].contains(&"other".to_string()), "{said:?}");
    }
}
