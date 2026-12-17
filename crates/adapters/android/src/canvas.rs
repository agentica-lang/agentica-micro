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

type Call = Result<HostCall, &'static str>;

pub struct Canvas<'a> {
    surface: &'a Surface,
    state: RefCell<State>,
}

#[derive(Default)]
struct State {
    words: Vec<u32>,
    next_ticket: u64,
    /// The tasks waiting for their frame to be taken.
    parked: Vec<u64>,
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
        let words = words(args)?;
        let start = self.words.len();
        self.words.push(op);
        self.words.extend(words);
        self.drawn(start)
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
        let start = self.words.len();
        self.words.extend([POLYGON, *color as u32, *count as u32]);
        self.words
            .extend(points.iter().filter_map(|point| match point {
                HostNode::Scalar(HostValue::Float(x)) => Some(number(*x)),
                _ => None,
            }));
        self.drawn(start)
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
        let start = self.words.len();
        text(
            &mut self.words,
            [*x, *y, *size, *anchor],
            *color as u32,
            line,
        );
        self.drawn(start)
    }

    /// Takes back the shape written from `start` when it does not fit, so
    /// the list always holds whole shapes.
    fn drawn(&mut self, start: usize) -> Call {
        if self.words.len() > MAX_WORDS {
            self.words.truncate(start);
            return Err(TOO_BIG);
        }
        Ok(HostCall::Done(HostValue::Void))
    }
}

fn event_value(event: Option<Event>) -> Call {
    let (tag, at) = match event {
        Some(Event::Down(x, y)) => ("Down", Some((x, y))),
        Some(Event::Move(x, y)) => ("Move", Some((x, y))),
        Some(Event::Up(x, y)) => ("Up", Some((x, y))),
        Some(Event::Back) => ("Back", None),
        None => ("Idle", None),
    };
    let mut tree = HostTree::default();
    let mut push = |node| tree.try_push(node).map_err(|_| "the app is out of memory");
    push(HostNode::Variant("Event", tag))?;
    if let Some((x, y)) = at {
        push(HostNode::Scalar(HostValue::Float(x.into())))?;
        push(HostNode::Scalar(HostValue::Float(y.into())))?;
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
        let frame = std::mem::take(&mut state.words);
        state.words.reserve(frame.len());
        self.surface.present(frame);
        let ticket = state.next_ticket;
        state.next_ticket += 1;
        state.parked.push(ticket);
        Ok(HostCall::Pending(ticket))
    }

    pub fn waits(&self) -> bool {
        !self.state.borrow().parked.is_empty()
    }

    /// The tickets to complete: all of them once the frame is taken.
    pub fn shown(&self) -> Vec<u64> {
        if !self.waits() || !self.surface.frame_taken() {
            return Vec::new();
        }
        std::mem::take(&mut self.state.borrow_mut().parked)
    }

    /// Runs `body` with the registry of the module; the VM that uses it
    /// lives inside `body`.
    pub fn with_functions<R>(&self, body: impl FnOnce(HostRegistry<'_>) -> R) -> R {
        use HostType::{Float, Int, String, Void};
        const POINT: &[HostType] = &[Float, Float];
        const EVENT: HostType = HostType::Enum(
            "Event",
            &[
                ("Down", POINT),
                ("Move", POINT),
                ("Up", POINT),
                ("Back", &[]),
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
        ];
        let cancel = |cancel: micro_ports::HostCancel| {
            self.state
                .borrow_mut()
                .parked
                .retain(|ticket| *ticket != cancel.ticket);
        };
        body(HostRegistry::new(&functions).on_cancel(&cancel))
    }
}
