//! The `Canvas` host module (`boards/android/canvas.agc`). Drawing writes
//! words into a list; `present` hands the list to the surface and parks the
//! task until the UI thread takes it. `wait` parks until there is an event.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use micro_hosted::heap;
use micro_ports::{
    HostCall, HostFunction, HostNode, HostRegistry, HostReturn, HostTree, HostType, HostValue,
};

use crate::surface::{Event, Surface, Wish};
use crate::tree::Tree;

/// The most words a frame may take; `Native.java` has the same limit.
pub const MAX_WORDS: usize = 1 << 18;

const CLEAR: u32 = 1;
const RECT: u32 = 2;
const CIRCLE: u32 = 3;
const LINE: u32 = 4;
const POLYGON: u32 = 5;
const TEXT: u32 = 6;
const CLIP: u32 = 7;
const TREE: u32 = 8;

const ARGUMENTS: &str = "unexpected arguments";
const TOO_BIG: &str = "the frame has too many shapes";
const PRESENTING: &str = "a frame waits for the screen already: only one task may present";

const ONLY_WIDGETS: &str = "a tree takes widgets and no shapes";
const NO_TREE: &str = "a widget needs a tree: call `tree` first";
const NO_LAST: &str = "the last frame was no tree";
const NOT_WHOLE: &str = "the tree lacks some of its widgets";

type Call = Result<HostCall, &'static str>;

const WAITING: &str = "another task waits for an event already";
const NEGATIVE: &str = "a wait cannot be negative";

/// The longest wait; a program that gets nothing waits again.
const MAX_WAIT_MS: u64 = 24 * 60 * 60 * 1000;

/// The width of one line of text at a size, or why there is none.
pub type Measure<'a> = &'a dyn Fn(f32, &str) -> Result<f32, &'static str>;

pub struct Canvas<'a> {
    surface: &'a Surface,
    measure: Measure<'a>,
    state: RefCell<State>,
}

/// The widths measured last, by size and text. A view asks for the same
/// ones in each frame.
#[derive(Default)]
struct Widths {
    known: HashMap<u32, HashMap<String, f32>>,
    count: usize,
}

impl Widths {
    /// What is kept at most: so many texts of so many bytes.
    const MAX_COUNT: usize = 1024;
    const MAX_BYTES: usize = 256;

    fn get(&self, size: f32, text: &str) -> Option<f32> {
        self.known.get(&size.to_bits())?.get(text).copied()
    }

    fn keep(&mut self, size: f32, text: String, width: f32) {
        if text.len() > Self::MAX_BYTES {
            return;
        }
        if self.count == Self::MAX_COUNT {
            *self = Self::default();
        }
        let sized = self.known.entry(size.to_bits()).or_default();
        if sized.insert(text, width).is_none() {
            self.count += 1;
        }
    }
}

/// A call parked in `wait`.
struct Waiting {
    ticket: u64,
    until: Instant,
}

#[derive(Default)]
struct State {
    words: Vec<u32>,
    /// The frame is a tree in place of shapes.
    tree: Option<Tree>,
    /// The version of the last tree; a run has each one once.
    version: i32,
    /// The last value that the run answered.
    heard: i32,
    next_ticket: u64,
    /// The call waiting for its frame to be taken.
    parked: Option<u64>,
    waiting: Option<Waiting>,
    widths: Widths,
}

fn number(x: f64) -> u32 {
    (x as f32).to_bits()
}

/// Floats and colors as words: every shape but the polygon and the text.
fn words(args: &[HostValue]) -> Result<Vec<u32>, &'static str> {
    args.iter()
        .map(|arg| match arg {
            HostValue::Float(x) => Ok(number(*x)),
            HostValue::Int(color) => Ok(*color as u32),
            _ => Err(ARGUMENTS),
        })
        .collect()
}

pub fn text(out: &mut Vec<u32>, place: [f64; 4], color: u32, text: &str) {
    out.push(TEXT);
    out.extend(place.map(number));
    out.push(color);
    string(out, text);
}

fn string(out: &mut Vec<u32>, text: &str) {
    out.push(text.len() as u32);
    out.extend(text.as_bytes().chunks(4).map(|chunk| {
        let mut word = [0; 4];
        word[..chunk.len()].copy_from_slice(chunk);
        u32::from_le_bytes(word)
    }));
}

pub fn clear(out: &mut Vec<u32>, color: u32) {
    out.clear();
    out.extend([CLEAR, color]);
}

impl State {
    fn ticket(&mut self) -> u64 {
        let ticket = self.next_ticket;
        self.next_ticket += 1;
        ticket
    }

    fn shape(&mut self, op: u32, args: &[HostValue]) -> Call {
        self.reserve(1 + args.len())?;
        let words = words(args)?;
        self.words.push(op);
        self.words.extend(words);
        Ok(HostCall::Done(HostValue::Void))
    }

    fn polygon(&mut self, args: &[HostValue]) -> Call {
        let [HostValue::Compound(points), HostValue::Int(color)] = args else {
            return Err(ARGUMENTS);
        };
        let [HostNode::List(count), points @ ..] = points.nodes() else {
            return Err(ARGUMENTS);
        };
        if *count < 6 || count % 2 != 0 {
            return Err("a polygon needs 3 points or more, as x and y pairs");
        }
        self.reserve(3 + count)?;
        self.words.extend([POLYGON, *color as u32, *count as u32]);
        self.words
            .extend(points.iter().filter_map(|point| match point {
                HostNode::Scalar(HostValue::Float(x)) => Some(number(*x)),
                _ => None,
            }));
        Ok(HostCall::Done(HostValue::Void))
    }

    fn text(&mut self, args: &[HostValue]) -> Call {
        use HostValue::{Float, Int, String};
        let [
            Float(x),
            Float(y),
            Float(size),
            Float(anchor),
            Int(color),
            String(line),
        ] = args
        else {
            return Err(ARGUMENTS);
        };
        self.reserve(7 + line.len().div_ceil(4))?;
        text(
            &mut self.words,
            [*x, *y, *size, *anchor],
            *color as u32,
            line,
        );
        Ok(HostCall::Done(HostValue::Void))
    }

    /// `words` are those of the widgets that `tree` has already.
    fn start_tree(&mut self, args: &[HostValue], tree: Tree, words: &[u32]) -> Call {
        let [HostValue::Int(heard)] = args else {
            return Err(ARGUMENTS);
        };
        self.heard = self.heard.max(*heard as i32);
        self.version = self.version.wrapping_add(1);
        self.words.clear();
        self.words
            .extend([TREE, self.version as u32, self.heard as u32]);
        self.words.extend(words);
        self.tree = Some(tree);
        Ok(HostCall::Done(HostValue::Int(self.version.into())))
    }

    /// Four numbers, how many texts, and those: the limits of `Tree` keep it under
    /// `MAX_WORDS`.
    fn widget(&mut self, args: &[HostValue]) -> Call {
        use HostValue::{Compound, Int, String};
        let [numbers @ .., Compound(texts)] = args else {
            return Err(ARGUMENTS);
        };
        let [Int(kind), Int(_), Int(_), Int(children)] = numbers else {
            return Err(ARGUMENTS);
        };
        let texts = texts.nodes().iter().filter_map(|node| match node {
            HostNode::Scalar(String(text)) => Some(text.as_str()),
            _ => None,
        });
        let tree = self.tree.as_mut().ok_or(NO_TREE)?;
        tree.add(*kind, *children, texts.clone())?;
        self.words.extend(words(numbers)?);
        self.words.push(texts.clone().count() as u32);
        texts.for_each(|text| string(&mut self.words, text));
        Ok(HostCall::Done(HostValue::Void))
    }

    /// Refuses a shape of `count` words that does not fit, before any of it
    /// is written, so the list always holds whole shapes.
    fn reserve(&mut self, count: usize) -> Result<(), &'static str> {
        if self.tree.is_some() {
            return Err(ONLY_WIDGETS);
        }
        if count > MAX_WORDS - self.words.len() {
            return Err(TOO_BIG);
        }
        self.words.reserve(count);
        Ok(())
    }
}

fn event_value(event: Option<Event>) -> Call {
    use HostValue::{Float, Int, String};
    let (tag, fields) = match event {
        Some(Event::Down(x, y)) => ("Down", vec![Float(x.into()), Float(y.into())]),
        Some(Event::Move(x, y)) => ("Move", vec![Float(x.into()), Float(y.into())]),
        Some(Event::Up(x, y)) => ("Up", vec![Float(x.into()), Float(y.into())]),
        Some(Event::Back) => ("Back", vec![]),
        Some(Event::Text(text)) => ("Text", vec![String(text)]),
        Some(Event::Backspace(_)) => ("Backspace", vec![]),
        Some(Event::Enter) => ("Enter", vec![]),
        Some(Event::Resize) => ("Resize", vec![]),
        Some(Event::Widget(used)) => {
            let numbers = [used.tree, used.number, used.serial, used.value];
            let mut fields = Vec::from(numbers.map(|number| Int(number.into())));
            fields.push(String(used.text));
            ("Widget", fields)
        }
        None => ("Idle", vec![]),
    };
    let mut tree = HostTree::default();
    let mut push = |node| tree.try_push(node).map_err(|_| "the app is out of memory");
    push(HostNode::Variant("Event", tag))?;
    for field in fields {
        push(HostNode::Scalar(field))?;
    }
    Ok(HostCall::Done(HostValue::Compound(tree)))
}

impl<'a> Canvas<'a> {
    pub fn new(surface: &'a Surface, measure: Measure<'a>) -> Self {
        Self {
            surface,
            measure,
            state: RefCell::default(),
        }
    }

    fn present(&self) -> Call {
        let mut state = self.state.borrow_mut();
        if state.parked.is_some() {
            return Err(PRESENTING);
        }
        if state.tree.take().is_some_and(|tree| !tree.is_whole()) {
            state.words.clear();
            return Err(NOT_WHOLE);
        }
        let frame = std::mem::take(&mut state.words);
        state.words.reserve(frame.len());
        self.surface.present(frame);
        let ticket = state.ticket();
        state.parked = Some(ticket);
        Ok(HostCall::Pending(ticket))
    }

    fn wait(&self, args: &[HostValue]) -> Call {
        let [HostValue::Int(ms)] = args else {
            return Err(ARGUMENTS);
        };
        let ms = u64::try_from(*ms).map_err(|_| NEGATIVE)?;
        let mut state = self.state.borrow_mut();
        if state.waiting.is_some() {
            return Err(WAITING);
        }
        let ticket = state.ticket();
        state.waiting = Some(Waiting {
            ticket,
            until: Instant::now() + Duration::from_millis(ms.min(MAX_WAIT_MS)),
        });
        Ok(HostCall::Pending(ticket))
    }

    fn text_width(&self, args: Vec<HostValue>) -> Call {
        let Ok([HostValue::Float(size), HostValue::String(text)]) =
            <[HostValue; 2]>::try_from(args)
        else {
            return Err(ARGUMENTS);
        };
        let size = size as f32;
        let widths = &mut self.state.borrow_mut().widths;
        let width = if let Some(width) = widths.get(size, &text) {
            width
        } else {
            let width = (self.measure)(size, &text)?;
            widths.keep(size, text, width);
            width
        };
        Ok(HostCall::Done(HostValue::Float(width.into())))
    }

    /// What the parked calls wait for, if there is any.
    pub fn wish(&self) -> Option<Wish> {
        let state = self.state.borrow();
        let event = state.waiting.as_ref().map(|wait| wait.until);
        (state.parked.is_some() || event.is_some()).then_some(Wish {
            frame: state.parked.is_some(),
            event,
        })
    }

    /// The ticket of a parked call that is over.
    pub fn over(&self) -> Option<u64> {
        let mut state = self.state.borrow_mut();
        if state.parked.is_some() && self.surface.frame_taken() {
            return state.parked.take();
        }
        let over = state
            .waiting
            .take_if(|wait| Instant::now() >= wait.until || self.surface.has_event());
        over.map(|wait| wait.ticket)
    }

    /// Runs `body` with the registry of the module; the VM that uses it
    /// lives inside `body`.
    pub fn with_functions<R>(&self, body: impl FnOnce(HostRegistry<'_>) -> R) -> R {
        use HostType::{Bool, Float, Int, String, Void};
        const POINT: &[HostType] = &[Float, Float];
        const EVENT: HostType = HostType::Enum(
            "Event",
            &[
                ("Down", POINT),
                ("Move", POINT),
                ("Up", POINT),
                ("Back", &[]),
                ("Text", &[String]),
                ("Backspace", &[]),
                ("Enter", &[]),
                ("Resize", &[]),
                ("Widget", &[Int, Int, Int, Int, String]),
                ("Idle", &[]),
            ],
        );
        let float = |x: f32| Ok(HostCall::Done(HostValue::Float(x.into())));
        let draw =
            |op: &dyn Fn(&mut State) -> Call| heap::host_io(|| op(&mut self.state.borrow_mut()));
        let width = |_: Vec<HostValue>| float(self.surface.size().0);
        let height = |_: Vec<HostValue>| float(self.surface.size().1);
        let clear = |args: Vec<HostValue>| {
            draw(&|state| {
                state.words.clear();
                state.tree = None;
                state.shape(CLEAR, &args)
            })
        };
        let tree =
            |args: Vec<HostValue>| draw(&|state| state.start_tree(&args, Tree::default(), &[]));
        let same_tree = |args: Vec<HostValue>| {
            let last = self.surface.last();
            match last.as_ref().map(|frame| frame.as_slice()) {
                Some([TREE, _, _, words @ ..]) => {
                    draw(&|state| state.start_tree(&args, Tree::whole(), words))
                }
                _ => Err(NO_LAST),
            }
        };
        let widget = |args: Vec<HostValue>| draw(&|state| state.widget(&args));
        let rect = |args: Vec<HostValue>| draw(&|state| state.shape(RECT, &args));
        let circle = |args: Vec<HostValue>| draw(&|state| state.shape(CIRCLE, &args));
        let line = |args: Vec<HostValue>| draw(&|state| state.shape(LINE, &args));
        let polygon = |args: Vec<HostValue>| draw(&|state| state.polygon(&args));
        let text = |args: Vec<HostValue>| draw(&|state| state.text(&args));
        let present = |_: Vec<HostValue>| heap::host_io(|| self.present());
        let clip = |args: Vec<HostValue>| draw(&|state| state.shape(CLIP, &args));
        let text_width = |args: Vec<HostValue>| heap::host_io(|| self.text_width(args));
        let wait = |args: Vec<HostValue>| self.wait(&args);
        let event = |_: Vec<HostValue>| heap::host_io(|| event_value(self.surface.pop()));
        let keyboard = |args: Vec<HostValue>| {
            let [HostValue::Bool(open)] = args[..] else {
                return Err(ARGUMENTS);
            };
            self.surface.ask_keyboard(open);
            Ok(HostCall::Done(HostValue::Void))
        };
        let function = |key, params, returns, call| HostFunction {
            key,
            params,
            returns: HostReturn::Value(returns),
            call,
        };
        let functions = [
            function("Canvas.width", &[], Float, &width),
            function("Canvas.height", &[], Float, &height),
            function("Canvas.clear", &[Int], Void, &clear),
            function(
                "Canvas.rect",
                &[Float, Float, Float, Float, Float, Int],
                Void,
                &rect,
            ),
            function("Canvas.circle", &[Float, Float, Float, Int], Void, &circle),
            function(
                "Canvas.line",
                &[Float, Float, Float, Float, Float, Int],
                Void,
                &line,
            ),
            function(
                "Canvas.polygon",
                &[HostType::List(&Float), Int],
                Void,
                &polygon,
            ),
            function(
                "Canvas.text",
                &[Float, Float, Float, Float, Int, String],
                Void,
                &text,
            ),
            function("Canvas.text_width", &[Float, String], Float, &text_width),
            function("Canvas.clip", &[Float, Float, Float, Float], Void, &clip),
            function("Canvas.tree", &[Int], Int, &tree),
            function("Canvas.same_tree", &[Int], Int, &same_tree),
            function(
                "Canvas.widget",
                &[Int, Int, Int, Int, HostType::List(&String)],
                Void,
                &widget,
            ),
            function("Canvas.present", &[], Void, &present),
            function("Canvas.wait", &[Int], Void, &wait),
            function("Canvas.event", &[], EVENT, &event),
            function("Canvas.keyboard", &[Bool], Void, &keyboard),
        ];
        let cancel = |cancel: micro_ports::HostCancel| {
            let mut state = self.state.borrow_mut();
            state.parked.take_if(|ticket| *ticket == cancel.ticket);
            state.waiting.take_if(|wait| wait.ticket == cancel.ticket);
        };
        body(HostRegistry::new(&functions).on_cancel(&cancel))
    }
}

#[cfg(test)]
mod tests {
    use super::Widths;

    #[test]
    fn the_kept_widths_have_a_limit() {
        let mut widths = Widths::default();
        widths.keep(9.0, "x".repeat(Widths::MAX_BYTES + 1), 1.0);
        assert_eq!(widths.count, 0);
        for i in 0..3000u16 {
            widths.keep(f32::from(i % 2), i.to_string(), f32::from(i));
            assert!(widths.count <= Widths::MAX_COUNT);
        }
        assert_eq!(widths.get(1.0, "2999"), Some(2999.0));
        assert_eq!(widths.get(0.0, "2999"), None);
        assert_eq!(widths.get(1.0, "1"), None);
    }
}
