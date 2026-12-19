//! The `Canvas` host module (`boards/android/canvas.agc`). Drawing writes
//! words into a list; `present` hands the list to the surface and parks the
//! task until the UI thread takes it. `wait` parks until there is an event.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::time::{Duration, Instant};

use micro_hosted::heap;
use micro_ports::{
    HostCall, HostFunction, HostNode, HostRegistry, HostReturn, HostTree, HostType, HostValue,
};

use crate::image::Image;
use crate::surface::{Event, Frame, Surface, Wish};
use crate::tree::Tree;

/// The most words a frame may take; `Native.java` has the same limit.
pub const MAX_WORDS: usize = 1 << 18;

const CLEAR: u32 = 1;
const RECT: u32 = 2;
const CIRCLE: u32 = 3;
const LINE: u32 = 4;
const POLYGON: u32 = 5;
const TEXT: u32 = 6;
const SPRITE: u32 = 7;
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

pub struct Canvas<'a> {
    surface: &'a Surface,
    state: RefCell<State>,
}

/// A call parked in `wait`.
struct Waiting {
    ticket: u64,
    until: Instant,
}

#[derive(Default)]
struct State {
    frame: Frame,
    /// The images that the program holds.
    images: BTreeMap<u32, Arc<Image>>,
    next_image: u32,
    image_bytes: Arc<AtomicUsize>,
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
        self.frame.words.push(op);
        self.frame.words.extend(words);
        Ok(HostCall::Done(HostValue::Void))
    }

    fn image(&mut self, args: &[HostValue]) -> Call {
        let [
            HostValue::Int(columns),
            HostValue::Bytes(pixels),
            HostValue::Compound(palette),
        ] = args
        else {
            return Err(ARGUMENTS);
        };
        let colors = palette.nodes().iter().filter_map(|node| match node {
            HostNode::Scalar(HostValue::Int(color)) => Some(*color as u32),
            _ => None,
        });
        let palette: Vec<u32> = colors.collect();
        let image = Image::new(*columns, pixels, &palette, &self.image_bytes)?;
        let id = self.next_image;
        self.next_image = id.wrapping_add(1);
        self.images.insert(id, Arc::new(image));
        Ok(HostCall::Done(HostValue::Resource(id.into())))
    }

    /// SPRITE v2 words (14): `SPRITE`, image id, columns, rows, the source
    /// rect in the image as `src_x, src_y, src_w, src_h` pixels, then
    /// `x, y, w, h` (each a Float's bits), the rotation in degrees,
    /// clockwise around the centre of the destination rect, and the tint
    /// `0xAARRGGBB` (`0xFFFFFFFF` is identity). `Frame.java` reads the
    /// same words. A source rect that is not inside the image goes out
    /// as it is named; `Painter` refuses it (draws nothing) before it
    /// reaches `drawBitmap`.
    ///
    /// `sprite` is the whole image, unrotated and untinted, so a program
    /// compiled when it was the only sprite call still runs.
    fn sprite(&mut self, args: &[HostValue]) -> Call {
        let [HostValue::Resource(id), place @ ..] = args else {
            return Err(ARGUMENTS);
        };
        let id = *id as u32;
        let place = words(place)?;
        let Some(image) = self.images.get(&id).map(Arc::clone) else {
            return Err(ARGUMENTS);
        };
        let source = [0, 0, image.columns as u32, image.rows() as u32];
        self.draw_sprite(id, image, source, place, number(0.0), 0xFFFF_FFFF)
    }

    /// As `sprite`, with the part of the image, the turn and the tint the
    /// program names. The destination comes first, as in `sprite`, then
    /// the source rect, the rotation and the tint.
    fn sprite_atlas(&mut self, args: &[HostValue]) -> Call {
        let [
            HostValue::Resource(id),
            HostValue::Float(x),
            HostValue::Float(y),
            HostValue::Float(w),
            HostValue::Float(h),
            HostValue::Int(src_x),
            HostValue::Int(src_y),
            HostValue::Int(src_w),
            HostValue::Int(src_h),
            HostValue::Float(rotation),
            HostValue::Int(tint),
        ] = args
        else {
            return Err(ARGUMENTS);
        };
        let id = *id as u32;
        let Some(image) = self.images.get(&id).map(Arc::clone) else {
            return Err(ARGUMENTS);
        };
        // A component outside the `i32` range becomes -1, which `Painter` refuses: casting
        // it straight to `u32` would wrap it to a rect inside the image (4294967297 -> 1).
        let source = [
            i32::try_from(*src_x).unwrap_or(-1) as u32,
            i32::try_from(*src_y).unwrap_or(-1) as u32,
            i32::try_from(*src_w).unwrap_or(-1) as u32,
            i32::try_from(*src_h).unwrap_or(-1) as u32,
        ];
        let place = vec![number(*x), number(*y), number(*w), number(*h)];
        self.draw_sprite(id, image, source, place, number(*rotation), *tint as u32)
    }

    fn draw_sprite(
        &mut self,
        id: u32,
        image: Arc<Image>,
        source: [u32; 4],
        place: Vec<u32>,
        rotation: u32,
        tint: u32,
    ) -> Call {
        self.reserve(10 + place.len())?;
        let sides = [image.columns as u32, image.rows() as u32];
        self.frame.images.entry(id).or_insert(image);
        self.frame.words.extend([SPRITE, id]);
        self.frame.words.extend(sides);
        self.frame.words.extend(source);
        self.frame.words.extend(place);
        self.frame.words.extend([rotation, tint]);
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
        self.frame
            .words
            .extend([POLYGON, *color as u32, *count as u32]);
        self.frame
            .words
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
            &mut self.frame.words,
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
        self.frame.clear();
        self.frame
            .words
            .extend([TREE, self.version as u32, self.heard as u32]);
        self.frame.words.extend(words);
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
        self.frame.words.extend(words(numbers)?);
        self.frame.words.push(texts.clone().count() as u32);
        texts.for_each(|text| string(&mut self.frame.words, text));
        Ok(HostCall::Done(HostValue::Void))
    }

    /// Refuses a shape of `count` words that does not fit, before any of it
    /// is written, so the list always holds whole shapes.
    fn reserve(&mut self, count: usize) -> Result<(), &'static str> {
        if self.tree.is_some() {
            return Err(ONLY_WIDGETS);
        }
        if count > MAX_WORDS - self.frame.words.len() {
            return Err(TOO_BIG);
        }
        self.frame.words.reserve(count);
        Ok(())
    }
}

fn event_value(event: Option<Event>) -> Call {
    use HostValue::{Float, Int, String};
    let (tag, fields) = match event {
        Some(Event::Down(id, x, y)) => (
            "Down",
            vec![Int(id.into()), Float(x.into()), Float(y.into())],
        ),
        Some(Event::Move(id, x, y)) => (
            "Move",
            vec![Int(id.into()), Float(x.into()), Float(y.into())],
        ),
        Some(Event::Up(id, x, y)) => ("Up", vec![Int(id.into()), Float(x.into()), Float(y.into())]),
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
        Some(Event::Sensor(kind, x, y, z)) => (
            "Sensor",
            vec![
                Int(kind.into()),
                Float(x.into()),
                Float(y.into()),
                Float(z.into()),
            ],
        ),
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

pub const IMAGE_RESOURCE: &str = "Image";

const TOUCH: &[HostType] = &[HostType::Int, HostType::Float, HostType::Float];
const EVENT: HostType = HostType::Enum(
    "Event",
    &[
        ("Down", TOUCH),
        ("Move", TOUCH),
        ("Up", TOUCH),
        ("Back", &[]),
        ("Text", &[HostType::String]),
        ("Backspace", &[]),
        ("Enter", &[]),
        ("Resize", &[]),
        (
            "Widget",
            &[
                HostType::Int,
                HostType::Int,
                HostType::Int,
                HostType::Int,
                HostType::String,
            ],
        ),
        (
            "Sensor",
            &[
                HostType::Int,
                HostType::Float,
                HostType::Float,
                HostType::Float,
            ],
        ),
        ("Idle", &[]),
    ],
);

/// How many variants `EVENT` has, counted from the descriptor: the
/// count the compatibility check in run.rs looks a program's `Event`
/// up by, as the VM's own conversion picks it.
pub const EVENT_VARIANTS: usize = match EVENT {
    HostType::Enum(_, variants) => variants.len(),
    _ => 0,
};

const NO_SCREEN: &str = "only the first VM has the screen";

type Handler<'a> = &'a dyn Fn(Vec<HostValue>) -> Call;

fn with_registry<R>(
    calls: [Handler<'_>; 18],
    cancel: Option<&dyn Fn(micro_ports::HostCancel)>,
    body: impl FnOnce(HostRegistry<'_>) -> R,
) -> R {
    use HostType::{Bool, Bytes, Float, Int, String, Void};
    const IMAGE: HostType = HostType::Resource(IMAGE_RESOURCE);
    let function = |key, params, returns, call| HostFunction {
        key,
        params,
        returns: HostReturn::Value(returns),
        call,
    };
    let functions = [
        function("Canvas.width", &[], Float, calls[0]),
        function("Canvas.height", &[], Float, calls[1]),
        function("Canvas.clear", &[Int], Void, calls[2]),
        function(
            "Canvas.rect",
            &[Float, Float, Float, Float, Float, Int],
            Void,
            calls[3],
        ),
        function("Canvas.circle", &[Float, Float, Float, Int], Void, calls[4]),
        function(
            "Canvas.line",
            &[Float, Float, Float, Float, Float, Int],
            Void,
            calls[5],
        ),
        function(
            "Canvas.polygon",
            &[HostType::List(&Float), Int],
            Void,
            calls[6],
        ),
        function(
            "Canvas.text",
            &[Float, Float, Float, Float, Int, String],
            Void,
            calls[7],
        ),
        function(
            "Canvas.image",
            &[Int, Bytes, HostType::List(&Int)],
            IMAGE,
            calls[8],
        ),
        function(
            "Canvas.sprite",
            &[IMAGE, Float, Float, Float, Float],
            Void,
            calls[9],
        ),
        function(
            "Canvas.sprite_atlas",
            &[
                IMAGE, Float, Float, Float, Float, Int, Int, Int, Int, Float, Int,
            ],
            Void,
            calls[10],
        ),
        function("Canvas.tree", &[Int], Int, calls[11]),
        function("Canvas.same_tree", &[Int], Int, calls[12]),
        function(
            "Canvas.widget",
            &[Int, Int, Int, Int, HostType::List(&String)],
            Void,
            calls[13],
        ),
        function("Canvas.present", &[], Void, calls[14]),
        function("Canvas.wait", &[Int], Void, calls[15]),
        function("Canvas.event", &[], EVENT, calls[16]),
        function("Canvas.keyboard", &[Bool], Void, calls[17]),
    ];
    let registry = HostRegistry::new(&functions);
    body(match cancel {
        Some(hook) => registry.on_cancel(hook),
        None => registry,
    })
}

/// Runs `body` with a `Canvas` registry whose calls all fail, for child VMs.
pub fn without_screen<R>(body: impl FnOnce(HostRegistry<'_>) -> R) -> R {
    let no_screen = |_: Vec<HostValue>| Err(NO_SCREEN);
    with_registry([&no_screen; 18], None, body)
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
        if state.tree.take().is_some_and(|tree| !tree.is_whole()) {
            state.frame.clear();
            return Err(NOT_WHOLE);
        }
        let frame = std::mem::take(&mut state.frame);
        state.frame.words.reserve(frame.words.len());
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

    /// Forgets an image that the program has dropped; a frame that shows it
    /// keeps it.
    pub fn release(&self, id: u64) {
        self.state.borrow_mut().images.remove(&(id as u32));
    }

    /// Runs `body` with the registry of the module; the VM that uses it
    /// lives inside `body`.
    pub fn with_functions<R>(&self, body: impl FnOnce(HostRegistry<'_>) -> R) -> R {
        let float = |x: f32| Ok(HostCall::Done(HostValue::Float(x.into())));
        let draw =
            |op: &dyn Fn(&mut State) -> Call| heap::host_io(|| op(&mut self.state.borrow_mut()));
        let width = |_: Vec<HostValue>| float(self.surface.size().0);
        let height = |_: Vec<HostValue>| float(self.surface.size().1);
        let clear = |args: Vec<HostValue>| {
            draw(&|state| {
                state.frame.clear();
                state.tree = None;
                state.shape(CLEAR, &args)
            })
        };
        let tree =
            |args: Vec<HostValue>| draw(&|state| state.start_tree(&args, Tree::default(), &[]));
        let same_tree = |args: Vec<HostValue>| {
            let last = self.surface.last();
            match last.as_ref().map(|frame| frame.words.as_slice()) {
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
        let image = |args: Vec<HostValue>| draw(&|state| state.image(&args));
        let sprite = |args: Vec<HostValue>| draw(&|state| state.sprite(&args));
        let sprite_atlas = |args: Vec<HostValue>| draw(&|state| state.sprite_atlas(&args));
        let present = |_: Vec<HostValue>| heap::host_io(|| self.present());
        let wait = |args: Vec<HostValue>| self.wait(&args);
        let event = |_: Vec<HostValue>| heap::host_io(|| event_value(self.surface.pop()));
        let keyboard = |args: Vec<HostValue>| {
            let [HostValue::Bool(open)] = args[..] else {
                return Err(ARGUMENTS);
            };
            self.surface.ask_keyboard(open);
            Ok(HostCall::Done(HostValue::Void))
        };
        let cancel = |cancel: micro_ports::HostCancel| {
            let mut state = self.state.borrow_mut();
            state.parked.take_if(|ticket| *ticket == cancel.ticket);
            state.waiting.take_if(|wait| wait.ticket == cancel.ticket);
        };
        with_registry(
            [
                &width,
                &height,
                &clear,
                &rect,
                &circle,
                &line,
                &polygon,
                &text,
                &image,
                &sprite,
                &sprite_atlas,
                &tree,
                &same_tree,
                &widget,
                &present,
                &wait,
                &event,
                &keyboard,
            ],
            Some(&cancel),
            body,
        )
    }
}
