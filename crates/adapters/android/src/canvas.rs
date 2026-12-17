//! The `Canvas` host module (`boards/android/canvas.agc`). Drawing writes
//! words into a list; `present` hands the list to the surface and parks the
//! task until the UI thread takes it.

use std::cell::RefCell;

use micro_hosted::heap;
use micro_ports::{
    HostCall, HostFunction, HostNode, HostRegistry, HostReturn, HostTree, HostType, HostValue,
};

use crate::surface::{Event, Surface};

/// The most words a frame may take; `Native.java` has the same limit.
pub const MAX_WORDS: usize = 1 << 18;

const CLEAR: u32 = 1;
const RECT: u32 = 2;
const CIRCLE: u32 = 3;
const LINE: u32 = 4;
const POLYGON: u32 = 5;
const TEXT: u32 = 6;

const ARGUMENTS: &str = "unexpected arguments";
const TOO_BIG: &str = "the frame has too many shapes";
const PRESENTING: &str = "a frame waits for the screen already: only one task may present";

type Call = Result<HostCall, &'static str>;

pub struct Canvas<'a> {
    surface: &'a Surface,
    state: RefCell<State>,
}

#[derive(Default)]
struct State {
    words: Vec<u32>,
    next_ticket: u64,
    /// The call waiting for its frame to be taken.
    parked: Option<u64>,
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

    /// Refuses a shape of `count` words that does not fit, before any of it
    /// is written, so the list always holds whole shapes.
    fn reserve(&mut self, count: usize) -> Result<(), &'static str> {
        if count > MAX_WORDS - self.words.len() {
            return Err(TOO_BIG);
        }
        self.words.reserve(count);
        Ok(())
    }
}

fn event_value(event: Option<Event>) -> Call {
    use HostValue::{Float, String};
    let (tag, fields) = match event {
        Some(Event::Down(x, y)) => ("Down", vec![Float(x.into()), Float(y.into())]),
        Some(Event::Move(x, y)) => ("Move", vec![Float(x.into()), Float(y.into())]),
        Some(Event::Up(x, y)) => ("Up", vec![Float(x.into()), Float(y.into())]),
        Some(Event::Back) => ("Back", vec![]),
        Some(Event::Text(text)) => ("Text", vec![String(text)]),
        Some(Event::Backspace(_)) => ("Backspace", vec![]),
        Some(Event::Enter) => ("Enter", vec![]),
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
    pub fn new(surface: &'a Surface) -> Self {
        Self {
            surface,
            state: RefCell::default(),
        }
    }

    fn present(&self) -> Call {
        let mut state = self.state.borrow_mut();
        if state.parked.is_some() {
            return Err(PRESENTING);
        }
        let frame = std::mem::take(&mut state.words);
        state.words.reserve(frame.len());
        self.surface.present(frame);
        let ticket = state.next_ticket;
        state.next_ticket += 1;
        state.parked = Some(ticket);
        Ok(HostCall::Pending(ticket))
    }

    pub fn waits(&self) -> bool {
        self.state.borrow().parked.is_some()
    }

    /// The ticket to complete, once the frame is taken.
    pub fn shown(&self) -> Option<u64> {
        if !self.waits() || !self.surface.frame_taken() {
            return None;
        }
        self.state.borrow_mut().parked.take()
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
                state.shape(CLEAR, &args)
            })
        };
        let rect = |args: Vec<HostValue>| draw(&|state| state.shape(RECT, &args));
        let circle = |args: Vec<HostValue>| draw(&|state| state.shape(CIRCLE, &args));
        let line = |args: Vec<HostValue>| draw(&|state| state.shape(LINE, &args));
        let polygon = |args: Vec<HostValue>| draw(&|state| state.polygon(&args));
        let text = |args: Vec<HostValue>| draw(&|state| state.text(&args));
        let present = |_: Vec<HostValue>| heap::host_io(|| self.present());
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
            function("Canvas.present", &[], Void, &present),
            function("Canvas.event", &[], EVENT, &event),
            function("Canvas.keyboard", &[Bool], Void, &keyboard),
        ];
        let cancel = |cancel: micro_ports::HostCancel| {
            self.state
                .borrow_mut()
                .parked
                .take_if(|ticket| *ticket == cancel.ticket);
        };
        body(HostRegistry::new(&functions).on_cancel(&cancel))
    }
}
