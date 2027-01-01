//! The host module `Canvas` (`canvas/src/canvas.agc`) over a `Screen`. Drawing
//! writes words into a list; `present` hands the list to the screen, and parks
//! the task to the next turn, or until the screen has taken the one before.
//! `wait` parks until there is an event.

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::time::Duration;

use micro_hosted::heap;
use micro_ports::{
    Clock, HostCall, HostCancel, HostFunction, HostNode, HostRegistry, HostReturn, HostTree,
    HostType, HostValue,
};

use crate::asset;
use crate::event::Event;
use crate::frame::{CIRCLE, CLEAR, Frame, LINE, MAX_WORDS, POLYGON, RECT, SPRITE, number, text};
use crate::image::{Image, SIZE, TOO_MANY};
use crate::layer::{Layer, MAX_LAYER_WORDS, Place};

const ARGUMENTS: &str = "unexpected arguments";
const TOO_BIG: &str = "the frame has too many shapes";
const PRESENTING: &str = "a frame waits for the screen already: only one task may present";

pub type Call = Result<HostCall, &'static str>;

const WAITING: &str = "another task waits for an event already";
const NEGATIVE: &str = "a wait cannot be negative";

/// The longest wait; a program that gets nothing waits again.
const MAX_WAIT_MS: u64 = 24 * 60 * 60 * 1000;
const MS: u64 = 1_000_000;

const SHEET: &str = "a sheet needs whole cells that are in the image, with an inset \
     under half of one, and a size above zero";
const TOO_MANY_SHEETS: &str = "a program holds up to 1024 sheets at a time";
const MAX_SHEETS: usize = 1024;

const RECORDING: &str = "a layer takes 2D drawings only: call `keep` first";
const NOT_RECORDING: &str = "there is no layer to keep: call `record` first";
const TOO_MANY_LAYERS: &str = "the layers take more than 1 MiB";

const NO_PICTURES: &str = "the app has no pictures to load";
const NOT_PNG: &str = "that asset is not a PNG picture";
const NO_ASSET: &str = "there is no bundled asset under that name";
const LOAD_FAILED: &str = "the picture could not be loaded";

/// What decodes the PNGs for `Canvas.load`. `bounds` gives the size of the
/// asset `name` packed as `width << 12 | height`, each side at most 2048, or -1
/// when there is no asset under `name`, -2 when it is not a PNG, -4 when a side
/// is past 2048 and -3 for any other failure. `pixels` puts the picture in
/// `out`, which holds exactly the pixels of that size, and gives their count, or
/// the same refusals. The sides are known before anything is decoded. Android
/// and iOS decode in `pixels`, once `Image` has room for the picture, and a page
/// before it is `ready`.
pub trait Pictures {
    /// Whether the two calls have their answers for `name`. A page cannot wait
    /// for a picture, so there the first call sends for it, and `Canvas.load`
    /// is parked until this is true.
    fn ready(&self, _name: &str) -> bool {
        true
    }

    /// No call needs `name` any more: a page drops what it has of it.
    fn forget(&self, _name: &str) {}

    fn bounds(&self, name: &str) -> i32;
    fn pixels(&self, name: &str, out: &mut [u32]) -> i32;
}

/// The refusal a bridge answer names, for the answers both calls share.
fn picture_refusal(code: i32) -> &'static str {
    match code {
        -1 => NO_ASSET,
        -2 => NOT_PNG,
        -4 => SIZE,
        _ => LOAD_FAILED,
    }
}

/// Where the frames go and the input comes from.
pub trait Screen {
    /// What an adapter draws under the shapes, or `()`.
    type Scene: Default;

    /// The width and the height that the program sees.
    fn size(&self) -> (f32, f32);

    /// The same with no keyboard over it: a drawing out of it never shows.
    fn full_size(&self) -> (f32, f32);

    /// Takes the frame, or gives it back while another one waits there.
    fn present(&self, frame: Frame<Self::Scene>) -> Option<Frame<Self::Scene>>;

    /// No frame waits to be shown.
    fn frame_taken(&self) -> bool;

    fn has_event(&self) -> bool;

    fn pop(&self) -> Option<Event>;
}

/// What the parked calls wait for: the first of the two.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wish {
    /// No frame waits to be shown.
    pub frame: bool,
    /// There is an event to read, or so much time is over.
    pub event: Option<Duration>,
}

/// A frame that an adapter makes in place of shapes, by why it refuses them.
pub struct Other {
    pub shape: &'static str,
    /// Why it cannot be shown yet.
    pub present: Option<&'static str>,
}

pub struct Canvas<'a, S: Screen> {
    screen: &'a S,
    clock: &'a dyn Clock,
    pictures: Option<&'a dyn Pictures>,
    state: RefCell<State<S::Scene>>,
}

/// A parked call about the screen.
enum Asked<S> {
    /// The frame, while the screen has no room for it.
    Present {
        held: Option<Frame<S>>,
        until_taken: bool,
    },
    /// A call of the adapter (`when_idle`), taken back or not.
    Idle { taken_back: bool },
}

/// A parked call that is over.
#[derive(Debug, PartialEq)]
pub enum Over {
    Done(u64),
    Loaded {
        ticket: u64,
        outcome: Result<HostValue, &'static str>,
    },
    /// One of `when_idle`, which the adapter answers.
    Idle {
        ticket: u64,
        taken_back: bool,
    },
}

/// A call parked in `wait`.
struct Waiting {
    ticket: u64,
    until_ns: u64,
}

#[derive(Default)]
struct State<S> {
    frame: Frame<S>,
    /// The images that the program holds.
    images: BTreeMap<u32, Arc<Image>>,
    next_image: u32,
    sheets: BTreeMap<u32, Sheet>,
    next_sheet: u32,
    layers: BTreeMap<u32, Layer>,
    next_layer: u32,
    /// The frame, while `frame` is a layer that the program records.
    under: Option<Frame<S>>,
    image_bytes: Arc<AtomicUsize>,
    /// The frame has no shapes.
    other: Option<Other>,
    next_ticket: u64,
    present_waits: bool,
    /// Served in order: only the first one may use the screen.
    asked: VecDeque<(u64, Asked<S>)>,
    waiting: Option<Waiting>,
    /// The calls parked in `load`, with the name of the picture.
    loading: Vec<(u64, String)>,
}

/// The cells of an image, in rows. It holds the image too, so the program may
/// drop that one.
struct Sheet {
    image_id: u32,
    image: Arc<Image>,
    columns: u32,
    rows: u32,
    cell: u32,
    inset: u32,
    size: f64,
    foot: f64,
}

impl Sheet {
    /// The left, the top, the width and the height of a cell, as `sprite_atlas`
    /// takes them: `None` where nothing of it would show.
    fn place(&self, [x, y, scale, turn]: [f64; 4], screen: Option<(f32, f32)>) -> Option<[f64; 4]> {
        let size = self.size * scale.abs();
        // What the inset leaves out is not drawn, so the rest keeps its size.
        let edge = size * f64::from(self.inset) / f64::from(self.cell);
        let side = size - edge * 2.0;
        let (left, top) = (x - size / 2.0 + edge, y - size * self.foot + edge);
        let shown = [left, top, side, turn].map(|number| number as f32);
        if !shown.iter().all(|number| number.is_finite()) || shown[2] == 0.0 {
            return None;
        }
        // However it turns, it goes less than a side from its middle.
        let near =
            |start: f64, end: f32| start + side * 1.5 > 0.0 && start - side / 2.0 < end.into();
        let shows = |(width, height)| near(left, width) && near(top, height);
        screen
            .is_none_or(shows)
            .then_some([left, top, side.copysign(scale), side])
    }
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

impl<S: Default> State<S> {
    fn ticket(&mut self) -> u64 {
        let ticket = self.next_ticket;
        self.next_ticket += 1;
        ticket
    }

    fn ask(&mut self, asked: Asked<S>) -> HostCall {
        let ticket = self.ticket();
        self.asked.push_back((ticket, asked));
        HostCall::Pending(ticket)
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
        Ok(HostCall::Done(self.insert(image)))
    }

    fn insert(&mut self, image: Image) -> HostValue {
        let id = self.next_image;
        self.next_image = id.wrapping_add(1);
        self.images.insert(id, Arc::new(image));
        HostValue::Resource(id.into())
    }

    fn load(&mut self, args: &[HostValue], pictures: Option<&dyn Pictures>) -> Call {
        let [HostValue::String(name)] = args else {
            return Err(ARGUMENTS);
        };
        asset::path(name)?;
        let Some(pictures) = pictures else {
            return Err(NO_PICTURES);
        };
        if !pictures.ready(name) {
            let ticket = self.ticket();
            self.loading.push((ticket, name.to_string()));
            return Ok(HostCall::Pending(ticket));
        }
        self.ready_picture(name, pictures).map(HostCall::Done)
    }

    fn ready_picture(
        &mut self,
        name: &str,
        pictures: &dyn Pictures,
    ) -> Result<HostValue, &'static str> {
        let outcome = self.picture(name, pictures);
        self.forget(name, pictures);
        outcome
    }

    /// Unless another parked load has that name.
    fn forget(&self, name: &str, pictures: &dyn Pictures) {
        if !self.loading.iter().any(|(_, other)| other == name) {
            pictures.forget(name);
        }
    }

    /// A PNG bundled as an asset, decoded by `Pictures`, as an image like
    /// `image` makes. The size is asked for and charged before the pixels are,
    /// so a picture past the caps of `Image` is refused without them.
    fn picture(&mut self, name: &str, pictures: &dyn Pictures) -> Result<HostValue, &'static str> {
        let packed = pictures.bounds(name);
        if packed < 0 {
            return Err(picture_refusal(packed));
        }
        let columns = i64::from(packed >> 12);
        let rows = i64::from(packed & 0xFFF);
        let (columns, rows) = (usize::try_from(columns), usize::try_from(rows));
        let (Ok(columns), Ok(rows)) = (columns, rows) else {
            return Err(SIZE);
        };
        let sides = 1..=crate::image::MAX_SIDE;
        if !sides.contains(&columns) || !sides.contains(&rows) {
            return Err(SIZE);
        }
        if !Image::fits(columns, rows, &self.image_bytes) {
            return Err(TOO_MANY);
        }
        let count = columns * rows;
        let mut pixels = Vec::new();
        pixels.try_reserve(count).map_err(|_| TOO_MANY)?;
        pixels.resize(count, 0);
        let decoded = pictures.pixels(name, &mut pixels);
        if decoded != count as i32 {
            return Err(if decoded < 0 {
                picture_refusal(decoded)
            } else {
                LOAD_FAILED
            });
        }
        let image = Image::from_argb(columns as i64, rows as i64, pixels, &self.image_bytes)?;
        Ok(self.insert(image))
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
        let place = words(place)?.try_into().map_err(|_| ARGUMENTS)?;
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
        let place = [number(*x), number(*y), number(*w), number(*h)];
        self.draw_sprite(id, image, source, place, number(*rotation), *tint as u32)
    }

    fn draw_sprite(
        &mut self,
        id: u32,
        image: Arc<Image>,
        source: [u32; 4],
        place: [u32; 4],
        rotation: u32,
        tint: u32,
    ) -> Call {
        self.reserve(14)?;
        let sides = [image.columns as u32, image.rows() as u32];
        self.frame.images.entry(id).or_insert(image);
        self.frame.words.extend([SPRITE, id]);
        self.frame.words.extend(sides);
        self.frame.words.extend(source);
        self.frame.words.extend(place);
        self.frame.words.extend([rotation, tint]);
        Ok(HostCall::Done(HostValue::Void))
    }

    fn sheet(&mut self, args: &[HostValue]) -> Call {
        let [
            HostValue::Resource(id),
            HostValue::Int(columns),
            HostValue::Int(cell),
            HostValue::Int(inset),
            HostValue::Float(size),
            HostValue::Float(foot),
        ] = args
        else {
            return Err(ARGUMENTS);
        };
        let image_id = *id as u32;
        let image = self
            .images
            .get(&image_id)
            .map(Arc::clone)
            .ok_or(ARGUMENTS)?;
        let side = 1..=image.columns.min(image.rows()) as i64;
        let whole = side.contains(cell) && (1..=image.columns as i64 / cell).contains(columns);
        let inside = whole && *inset >= 0 && *inset < (cell + 1) / 2;
        if !inside || !size.is_finite() || *size <= 0.0 || !foot.is_finite() {
            return Err(SHEET);
        }
        if self.sheets.len() >= MAX_SHEETS {
            return Err(TOO_MANY_SHEETS);
        }
        let sheet = Sheet {
            image_id,
            columns: *columns as u32,
            rows: (image.rows() as i64 / cell) as u32,
            image,
            cell: *cell as u32,
            inset: *inset as u32,
            size: *size,
            foot: *foot,
        };
        let id = self.next_sheet;
        self.next_sheet = id.wrapping_add(1);
        self.sheets.insert(id, sheet);
        Ok(HostCall::Done(HostValue::Resource(id.into())))
    }

    fn record(&mut self) -> Call {
        self.not_recording()?;
        self.reserve(0)?;
        self.under = Some(std::mem::take(&mut self.frame));
        Ok(HostCall::Done(HostValue::Void))
    }

    /// Refuses what no layer takes. It ends the recording too: the task that
    /// began it may be gone, and nothing else would.
    fn not_recording(&mut self) -> Result<(), &'static str> {
        match self.under.take() {
            Some(frame) => {
                self.frame = frame;
                Err(RECORDING)
            }
            None => Ok(()),
        }
    }

    fn keep(&mut self) -> Call {
        let under = self.under.take().ok_or(NOT_RECORDING)?;
        let layer = Layer::new(std::mem::replace(&mut self.frame, under));
        let words: usize = self.layers.values().map(Layer::words).sum();
        if words + layer.words() > MAX_LAYER_WORDS {
            return Err(TOO_MANY_LAYERS);
        }
        let id = self.next_layer;
        self.next_layer = id.wrapping_add(1);
        self.layers.insert(id, layer);
        Ok(HostCall::Done(HostValue::Resource(id.into())))
    }

    fn layer(&mut self, args: &[HostValue], screen: (f32, f32)) -> Call {
        let [
            HostValue::Resource(id),
            HostValue::Float(x),
            HostValue::Float(y),
            HostValue::Float(scale),
        ] = *args
        else {
            return Err(ARGUMENTS);
        };
        self.reserve(0)?;
        let screen = self.on_screen(screen);
        let layer = self.layers.get(&(id as u32)).ok_or(ARGUMENTS)?;
        let place = Place {
            x,
            y,
            scale,
            screen,
        };
        let finite = [x, y, scale].iter().all(|number| number.is_finite());
        if finite && scale > 0.0 && !layer.draw(&mut self.frame, place) {
            return Err(TOO_BIG);
        }
        Ok(HostCall::Done(HostValue::Void))
    }

    /// A layer has all its drawings: it may move to the screen later.
    fn on_screen(&self, screen: (f32, f32)) -> Option<(f32, f32)> {
        self.under.is_none().then_some(screen)
    }

    /// The words of a `sprite_atlas`, so the painters know nothing of sheets.
    fn cell(&mut self, args: &[HostValue], screen: (f32, f32)) -> Call {
        let [
            HostValue::Resource(id),
            HostValue::Int(index),
            HostValue::Float(x),
            HostValue::Float(y),
            HostValue::Float(scale),
            HostValue::Float(turn),
            HostValue::Int(tint),
        ] = args
        else {
            return Err(ARGUMENTS);
        };
        // An error in a tree also where nothing would show.
        self.reserve(0)?;
        let sheet = self.sheets.get(&(*id as u32)).ok_or(ARGUMENTS)?;
        let cells = sheet.columns * sheet.rows;
        let index = u32::try_from(*index).ok().filter(|index| *index < cells);
        let place = sheet.place([*x, *y, *scale, *turn], self.on_screen(screen));
        let (Some(index), Some(place)) = (index, place) else {
            return Ok(HostCall::Done(HostValue::Void));
        };
        let from = sheet.cell - sheet.inset * 2;
        let source = [
            index % sheet.columns * sheet.cell + sheet.inset,
            index / sheet.columns * sheet.cell + sheet.inset,
            from,
            from,
        ];
        let (id, image) = (sheet.image_id, Arc::clone(&sheet.image));
        let place = place.map(number);
        self.draw_sprite(id, image, source, place, number(*turn), *tint as u32)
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

    /// Refuses a shape of `count` words that does not fit, before any of it
    /// is written, so the list always holds whole shapes.
    fn reserve(&mut self, count: usize) -> Result<(), &'static str> {
        if let Some(other) = &self.other {
            return Err(other.shape);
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
pub const SHEET_RESOURCE: &str = "Sheet";
pub const LAYER_RESOURCE: &str = "Layer";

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

type Handler<'a> = dyn Fn(Vec<HostValue>) -> Call + 'a;

fn table<'a>(calls: [&'a Handler<'a>; 21]) -> [HostFunction<'a>; 21] {
    use HostType::{Bool, Bytes, Float, Int, String, Void};
    const IMAGE: HostType = HostType::Resource(IMAGE_RESOURCE);
    const SHEET: HostType = HostType::Resource(SHEET_RESOURCE);
    const LAYER: HostType = HostType::Resource(LAYER_RESOURCE);
    let function = |key, params, returns, call| HostFunction {
        key,
        params,
        returns: HostReturn::Value(returns),
        call,
    };
    [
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
        function("Canvas.present", &[], Void, calls[11]),
        function("Canvas.wait", &[Int], Void, calls[12]),
        function("Canvas.event", &[], EVENT, calls[13]),
        function("Canvas.load", &[String], IMAGE, calls[14]),
        function("Canvas.present_waits", &[Bool], Void, calls[15]),
        function(
            "Canvas.sheet",
            &[IMAGE, Int, Int, Int, Float, Float],
            SHEET,
            calls[16],
        ),
        function(
            "Canvas.cell",
            &[SHEET, Int, Float, Float, Float, Float, Int],
            Void,
            calls[17],
        ),
        function("Canvas.record", &[], Void, calls[18]),
        function("Canvas.keep", &[], LAYER, calls[19]),
        function(
            "Canvas.layer",
            &[LAYER, Float, Float, Float],
            Void,
            calls[20],
        ),
    ]
}

/// What the functions of a `Canvas` do. It may live as long as the canvas, for
/// an adapter that cannot keep its VM inside a call.
pub struct Calls<'a> {
    functions: [Box<Handler<'a>>; 21],
    cancel: Box<dyn Fn(HostCancel) + 'a>,
}

impl Calls<'_> {
    /// They all fail, for child VMs.
    pub fn without_screen() -> Self {
        Self {
            functions: std::array::from_fn(|_| Box::new(|_: Vec<HostValue>| Err(NO_SCREEN)) as _),
            cancel: Box::new(|_| {}),
        }
    }

    pub fn functions(&self) -> [HostFunction<'_>; 21] {
        table(self.functions.each_ref().map(|call| &**call))
    }

    /// The hook for the `functions`: an adapter that makes its own registry
    /// attaches it, or a cancelled call stays parked.
    pub fn cancel(&self) -> &dyn Fn(HostCancel) {
        &*self.cancel
    }
}

/// Runs `body` with a `Canvas` registry whose calls all fail, for child VMs.
pub fn without_screen<R>(body: impl FnOnce(HostRegistry<'_>) -> R) -> R {
    body(HostRegistry::new(&Calls::without_screen().functions()))
}

impl<'a, S: Screen> Canvas<'a, S> {
    pub fn new(screen: &'a S, clock: &'a dyn Clock, pictures: Option<&'a dyn Pictures>) -> Self {
        Self {
            screen,
            clock,
            pictures,
            state: RefCell::default(),
        }
    }

    /// An adapter puts here what it draws under the shapes, once `can_draw`
    /// let it.
    pub fn scene<R>(&self, op: impl FnOnce(&mut Option<S::Scene>) -> R) -> R {
        op(&mut self.state.borrow_mut().frame.scene)
    }

    pub fn can_draw(&self) -> Result<(), &'static str> {
        let mut state = self.state.borrow_mut();
        state.not_recording()?;
        state.reserve(0)
    }

    /// Starts a frame that an adapter makes in place of shapes.
    pub fn start_other(&self, other: Other, words: &[&[u32]]) -> Result<(), &'static str> {
        let mut state = self.state.borrow_mut();
        state.not_recording()?;
        state.frame.clear();
        for part in words {
            state.frame.words.extend_from_slice(part);
        }
        state.other = Some(other);
        Ok(())
    }

    /// The frame that `start_other` began, while it is the one that is made.
    pub fn other<R>(&self, op: impl FnOnce(&mut Other, &mut Vec<u32>) -> R) -> Option<R> {
        let state = &mut *self.state.borrow_mut();
        let other = state.other.as_mut()?;
        Some(op(other, &mut state.frame.words))
    }

    fn draw(&self, op: impl FnOnce(&mut State<S::Scene>) -> Call) -> Call {
        heap::host_io(|| op(&mut self.state.borrow_mut()))
    }

    fn load(&self, args: &[HostValue]) -> Call {
        self.state.borrow_mut().load(args, self.pictures)
    }

    fn present(&self) -> Call {
        let mut state = self.state.borrow_mut();
        state.not_recording()?;
        let presents = |(_, asked): &(_, Asked<_>)| matches!(asked, Asked::Present { .. });
        if state.asked.iter().any(presents) {
            return Err(PRESENTING);
        }
        if let Some(error) = state.other.take().and_then(|other| other.present) {
            state.frame.clear();
            return Err(error);
        }
        let frame = std::mem::take(&mut state.frame);
        state.frame.words.reserve(frame.words.len());
        let held = if state.asked.is_empty() {
            self.screen.present(frame)
        } else {
            Some(frame)
        };
        let until_taken = state.present_waits;
        // Also with the frame in its place: a turn has to end for the other
        // tasks to run and for the images dropped in it to go away.
        Ok(state.ask(Asked::Present { held, until_taken }))
    }

    fn present_waits(&self, args: &[HostValue]) -> Call {
        let [HostValue::Bool(on)] = args else {
            return Err(ARGUMENTS);
        };
        self.state.borrow_mut().present_waits = *on;
        Ok(HostCall::Done(HostValue::Void))
    }

    /// Parks a call of the adapter until the screen has taken the frames from
    /// before it: `over` gives it back. `None` when it has them already.
    pub fn when_idle(&self) -> Option<HostCall> {
        let mut state = self.state.borrow_mut();
        let idle = state.asked.is_empty() && self.screen.frame_taken();
        (!idle).then(|| state.ask(Asked::Idle { taken_back: false }))
    }

    /// Ends the calls that `when_idle` parked.
    pub fn take_back(&self) {
        for (_, asked) in &mut self.state.borrow_mut().asked {
            if let Asked::Idle { taken_back } = asked {
                *taken_back = true;
            }
        }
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
            until_ns: self.clock.now_ns() + ms.min(MAX_WAIT_MS) * MS,
        });
        Ok(HostCall::Pending(ticket))
    }

    /// What the parked calls wait for, if there is any.
    pub fn wish(&self) -> Option<Wish> {
        let state = self.state.borrow();
        let asked = state.asked.front().map(|(_, asked)| asked);
        let event = match asked {
            Some(
                Asked::Idle { taken_back: true }
                | Asked::Present {
                    held: None,
                    until_taken: false,
                },
            ) => Some(Duration::ZERO),
            _ => state.waiting.as_ref().map(|wait| {
                Duration::from_nanos(wait.until_ns.saturating_sub(self.clock.now_ns()))
            }),
        };
        let frame = asked.is_some();
        let waits = frame || event.is_some() || !state.loading.is_empty();
        waits.then_some(Wish { frame, event })
    }

    /// A parked call that is over.
    pub fn over(&self) -> Option<Over> {
        let mut state = self.state.borrow_mut();
        if let Some((ticket, asked)) = state.asked.front_mut() {
            let ticket = *ticket;
            let over = match asked {
                Asked::Present { held, until_taken } => {
                    *held = held.take().and_then(|frame| self.screen.present(frame));
                    let over = held.is_none() && (!*until_taken || self.screen.frame_taken());
                    over.then_some(Over::Done(ticket))
                }
                Asked::Idle { taken_back } => {
                    let taken_back = *taken_back;
                    (taken_back || self.screen.frame_taken())
                        .then_some(Over::Idle { ticket, taken_back })
                }
            };
            if over.is_some() {
                state.asked.pop_front();
                return over;
            }
        }
        if let Some(pictures) = self.pictures {
            let ready = |(_, name): &(u64, String)| pictures.ready(name);
            if let Some(at) = state.loading.iter().position(ready) {
                let (ticket, name) = state.loading.remove(at);
                let outcome = state.ready_picture(&name, pictures);
                return Some(Over::Loaded { ticket, outcome });
            }
        }
        let over = state
            .waiting
            .take_if(|wait| self.clock.now_ns() >= wait.until_ns || self.screen.has_event());
        over.map(|wait| Over::Done(wait.ticket))
    }

    /// Forgets what the program has dropped; a frame that shows an image,
    /// a sheet of it and a layer with it keep it.
    pub fn release(&self, name: &str, id: u64) {
        let mut state = self.state.borrow_mut();
        let id = id as u32;
        match name {
            IMAGE_RESOURCE => drop(state.images.remove(&id)),
            SHEET_RESOURCE => drop(state.sheets.remove(&id)),
            LAYER_RESOURCE => drop(state.layers.remove(&id)),
            _ => {}
        }
    }

    fn cancel(&self, ticket: u64) {
        let mut state = self.state.borrow_mut();
        state.asked.retain(|(asked, _)| *asked != ticket);
        let loading = state.loading.iter().position(|(load, _)| *load == ticket);
        if let (Some(at), Some(pictures)) = (loading, self.pictures) {
            let (_, name) = state.loading.remove(at);
            state.forget(&name, pictures);
        }
        state.waiting.take_if(|wait| wait.ticket == ticket);
    }

    pub fn calls(&'a self) -> Calls<'a> {
        let float = |x: f32| Ok(HostCall::Done(HostValue::Float(x.into())));
        let functions: [Box<Handler<'a>>; 21] = [
            Box::new(move |_| float(self.screen.size().0)),
            Box::new(move |_| float(self.screen.size().1)),
            Box::new(move |args| {
                self.draw(|state| {
                    state.not_recording()?;
                    state.frame.clear();
                    state.other = None;
                    state.shape(CLEAR, &args)
                })
            }),
            Box::new(move |args| self.draw(|state| state.shape(RECT, &args))),
            Box::new(move |args| self.draw(|state| state.shape(CIRCLE, &args))),
            Box::new(move |args| self.draw(|state| state.shape(LINE, &args))),
            Box::new(move |args| self.draw(|state| state.polygon(&args))),
            Box::new(move |args| self.draw(|state| state.text(&args))),
            Box::new(move |args| self.draw(|state| state.image(&args))),
            Box::new(move |args| self.draw(|state| state.sprite(&args))),
            Box::new(move |args| self.draw(|state| state.sprite_atlas(&args))),
            Box::new(move |_| heap::host_io(|| self.present())),
            Box::new(move |args| self.wait(&args)),
            Box::new(move |_| heap::host_io(|| event_value(self.screen.pop()))),
            Box::new(move |args| heap::host_io(|| self.load(&args))),
            Box::new(move |args| self.present_waits(&args)),
            Box::new(move |args| self.draw(|state| state.sheet(&args))),
            Box::new(move |args| {
                let screen = self.screen.full_size();
                self.draw(|state| state.cell(&args, screen))
            }),
            Box::new(move |_| self.draw(|state| state.record())),
            Box::new(move |_| self.draw(|state| state.keep())),
            Box::new(move |args| {
                let screen = self.screen.full_size();
                self.draw(|state| state.layer(&args, screen))
            }),
        ];
        Calls {
            functions,
            cancel: Box::new(|cancel| self.cancel(cancel.ticket)),
        }
    }

    /// Runs `body` with the registry of the module; the VM that uses it
    /// lives inside `body`.
    pub fn with_functions<R>(&self, body: impl FnOnce(HostRegistry<'_>) -> R) -> R {
        let calls = self.calls();
        body(HostRegistry::new(&calls.functions()).on_cancel(calls.cancel()))
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    /// A screen in memory, with the frame that waits there.
    #[derive(Default)]
    struct Glass {
        next: RefCell<Option<Frame>>,
        event: Cell<bool>,
        now_ns: Cell<u64>,
    }

    impl Screen for Glass {
        type Scene = ();

        fn size(&self) -> (f32, f32) {
            (400.0, 800.0)
        }

        fn full_size(&self) -> (f32, f32) {
            self.size()
        }

        fn present(&self, frame: Frame) -> Option<Frame> {
            let mut next = self.next.borrow_mut();
            if next.is_some() {
                return Some(frame);
            }
            *next = Some(frame);
            None
        }

        fn frame_taken(&self) -> bool {
            self.next.borrow().is_none()
        }

        fn has_event(&self) -> bool {
            self.event.get()
        }

        fn pop(&self) -> Option<Event> {
            self.event.take().then_some(Event::Back)
        }
    }

    impl Clock for Glass {
        fn now_ns(&self) -> u64 {
            self.now_ns.get()
        }
    }

    /// The bridge in memory: `packed` is what `bounds` answers, and
    /// `pixels` fills the buffer it is given, short when `short`.
    struct Fake {
        packed: i32,
        fill: u32,
        short: bool,
        /// When set, `pixels` answers this code instead of decoding.
        fail_pixels: i32,
        bounds_calls: Cell<i32>,
        pixels_calls: Cell<i32>,
        on_its_way: Cell<bool>,
        forgotten: RefCell<Vec<String>>,
    }

    impl Fake {
        fn new(packed: i32) -> Self {
            Self {
                packed,
                fill: 0xFFFF_FFFF,
                short: false,
                fail_pixels: 0,
                bounds_calls: Cell::new(0),
                pixels_calls: Cell::new(0),
                on_its_way: Cell::new(false),
                forgotten: RefCell::default(),
            }
        }
    }

    impl Pictures for Fake {
        fn ready(&self, _name: &str) -> bool {
            !self.on_its_way.get()
        }

        fn forget(&self, name: &str) {
            self.forgotten.borrow_mut().push(name.into());
        }

        fn bounds(&self, _name: &str) -> i32 {
            self.bounds_calls.set(self.bounds_calls.get() + 1);
            self.packed
        }

        fn pixels(&self, _name: &str, out: &mut [u32]) -> i32 {
            self.pixels_calls.set(self.pixels_calls.get() + 1);
            if self.fail_pixels != 0 {
                return self.fail_pixels;
            }
            out.fill(self.fill);
            let count = out.len() as i32;
            if self.short { count - 1 } else { count }
        }
    }

    /// Runs `body` with the registry over `pictures`, a caller by key,
    /// and the screen the frames land on.
    fn offered(
        pictures: Option<&Fake>,
        body: impl FnOnce(&Glass, &dyn Fn(&str, Vec<HostValue>) -> Call),
    ) {
        let glass = Glass::default();
        let canvas = Canvas::new(&glass, &glass, pictures.map(|fake| fake as &dyn Pictures));
        canvas.with_functions(|registry| {
            let call = |key: &str, args: Vec<HostValue>| {
                let function = registry
                    .functions()
                    .iter()
                    .find(|function| function.key == key)
                    .unwrap();
                (function.call)(args)
            };
            body(&glass, &call);
        });
    }

    fn floats(values: [f64; 4]) -> Vec<HostValue> {
        values
            .iter()
            .map(|value| HostValue::Float(*value))
            .collect()
    }

    #[test]
    fn loads_a_png_and_draws_part_of_it_with_its_alpha() {
        let fake = Fake::new((2 << 12) | 2);
        offered(Some(&fake), |glass, call| {
            let loaded = call("Canvas.load", vec![HostValue::String("tiles.png".into())]);
            assert_eq!(loaded, Ok(HostCall::Done(HostValue::Resource(0))));
            let mut args = vec![HostValue::Resource(0)];
            args.extend(floats([0.0, 0.0, 32.0, 32.0]));
            args.extend([
                HostValue::Int(0),
                HostValue::Int(0),
                HostValue::Int(2),
                HostValue::Int(2),
                HostValue::Float(0.0),
                HostValue::Int(0xFFFF_FFFF),
            ]);
            assert_eq!(
                call("Canvas.sprite_atlas", args),
                Ok(HostCall::Done(HostValue::Void))
            );
            assert!(matches!(
                call("Canvas.present", vec![]),
                Ok(HostCall::Pending(_))
            ));
            let frame = glass.next.take().unwrap();
            let image = frame.images.get(&0).unwrap();
            assert_eq!(image.columns, 2);
            assert_eq!(image.rows(), 2);
            assert_eq!(fake.pixels_calls.get(), 1);
        });
    }

    #[test]
    fn a_picture_on_its_way_parks_its_load() {
        // Two of them are more than the images may take.
        let fake = Fake::new((2048 << 12) | 2048);
        fake.on_its_way.set(true);
        let glass = Glass::default();
        let canvas = Canvas::new(&glass, &glass, Some(&fake));
        let load = |name: &str| canvas.load(&[HostValue::String(name.into())]);
        assert_eq!(load("a.png"), Ok(HostCall::Pending(0)));
        assert_eq!(load("b.png"), Ok(HostCall::Pending(1)));
        assert_eq!(load("b.png"), Ok(HostCall::Pending(2)));
        let forgotten = || fake.forgotten.take();
        let (frame, event) = (false, None);
        let wish = Some(Wish { frame, event });
        assert_eq!((canvas.wish(), canvas.over()), (wish, None));
        canvas.cancel(0);
        assert_eq!(forgotten(), ["a.png"]);
        fake.on_its_way.set(false);
        let (ticket, outcome) = (1, Ok(HostValue::Resource(0)));
        assert_eq!(canvas.over(), Some(Over::Loaded { ticket, outcome }));
        // The other load has the same name.
        assert_eq!(forgotten(), Vec::<String>::new());
        let (ticket, outcome) = (2, Err(TOO_MANY));
        assert_eq!(canvas.over(), Some(Over::Loaded { ticket, outcome }));
        assert_eq!(forgotten(), ["b.png"]);
        assert_eq!((canvas.wish(), canvas.over()), (None, None));
    }

    #[test]
    fn decoded_alpha_reaches_the_frame() {
        // A fake that answers distinct pixels, alpha included.
        struct Distinct;
        impl Pictures for Distinct {
            fn bounds(&self, _name: &str) -> i32 {
                (2 << 12) | 2
            }

            fn pixels(&self, _name: &str, out: &mut [u32]) -> i32 {
                out.copy_from_slice(&[0x0000_0000, 0x80FF_0000, 0xFF00_FF00, 0x0102_0304]);
                out.len() as i32
            }
        }
        let glass = Glass::default();
        let canvas = Canvas::new(&glass, &glass, Some(&Distinct));
        canvas.with_functions(|registry| {
            let load = registry
                .functions()
                .iter()
                .find(|function| function.key == "Canvas.load")
                .unwrap();
            assert_eq!(
                (load.call)(vec![HostValue::String("tiles.png".into())]),
                Ok(HostCall::Done(HostValue::Resource(0)))
            );
        });
        let state = canvas.state.borrow_mut();
        let image = state.images.get(&0).unwrap();
        assert_eq!(
            image.pixels,
            [0x0000_0000, 0x80FF_0000, 0xFF00_FF00, 0x0102_0304]
        );
    }

    #[test]
    fn refusals_decode_nothing() {
        for (packed, want) in [
            (-1, NO_ASSET),
            (-2, NOT_PNG),
            (-3, LOAD_FAILED),
            (-4, SIZE),
            ((2049 << 12) | 1, SIZE),
            ((1 << 12) | 2049, SIZE),
            (1, SIZE),
            (0, SIZE),
        ] {
            let fake = Fake::new(packed);
            offered(Some(&fake), |_, call| {
                assert_eq!(
                    call("Canvas.load", vec![HostValue::String("tiles.png".into())]),
                    Err(want),
                    "packed {packed}"
                );
            });
            assert_eq!(fake.pixels_calls.get(), 0, "packed {packed}");
        }
        let short = Fake {
            short: true,
            ..Fake::new((2 << 12) | 2)
        };
        offered(Some(&short), |_, call| {
            assert_eq!(
                call("Canvas.load", vec![HostValue::String("tiles.png".into())]),
                Err(LOAD_FAILED)
            );
        });
        // A refusal from `pixels` after a valid `bounds` names the same:
        // the picture refused at the second read is refused as such.
        for (code, want) in [(-1, NO_ASSET), (-2, NOT_PNG), (-4, SIZE), (-3, LOAD_FAILED)] {
            let fake = Fake {
                fail_pixels: code,
                ..Fake::new((2 << 12) | 2)
            };
            offered(Some(&fake), |_, call| {
                assert_eq!(
                    call("Canvas.load", vec![HostValue::String("tiles.png".into())]),
                    Err(want),
                    "pixels code {code}"
                );
            });
            assert_eq!(fake.pixels_calls.get(), 1, "pixels code {code}");
        }
        offered(None, |_, call| {
            assert_eq!(
                call("Canvas.load", vec![HostValue::String("tiles.png".into())]),
                Err(NO_PICTURES)
            );
        });
    }

    #[test]
    fn bad_names_are_refused_before_the_bridge() {
        let fake = Fake::new((2 << 12) | 2);
        offered(Some(&fake), |_, call| {
            for name in [
                "",
                "/tiles.png",
                "../tiles.png",
                "a//b.png",
                "a\\b.png",
                "a/./b.png",
            ] {
                assert!(
                    call("Canvas.load", vec![HostValue::String(name.into())]).is_err(),
                    "{name}"
                );
            }
            // 257 bytes is past the name cap, refused before the bridge.
            let long = "a".repeat(257);
            assert_eq!(
                call("Canvas.load", vec![HostValue::String(long)]),
                Err("a name is 1 to 256 bytes")
            );
            // 256 bytes reaches the bridge.
            let at_cap = "a".repeat(128) + "/" + &"a".repeat(123) + ".png";
            assert_eq!(at_cap.len(), 256);
            assert_eq!(
                call("Canvas.load", vec![HostValue::String(at_cap)]),
                Ok(HostCall::Done(HostValue::Resource(0)))
            );
        });
        assert_eq!(fake.bounds_calls.get(), 1);
    }

    #[test]
    fn a_layer_holds_its_images_and_takes_no_scene() {
        let fake = Fake::new((2048 << 12) | 2048);
        let glass = Glass::default();
        let canvas = Canvas::new(&glass, &glass, Some(&fake));
        canvas.with_functions(|registry| {
            let call = |key: &str, args: Vec<HostValue>| {
                let functions = registry.functions();
                let function = functions.iter().find(|function| function.key == key);
                (function.unwrap().call)(args)
            };
            let load = || call("Canvas.load", vec![HostValue::String("tiles.png".into())]);
            let place = |numbers: &[f64]| {
                let numbers = numbers.iter().map(|number| HostValue::Float(*number));
                [HostValue::Resource(0)]
                    .into_iter()
                    .chain(numbers)
                    .collect()
            };
            assert!(load().is_ok());
            assert!(call("Canvas.record", vec![]).is_ok());
            assert_eq!(canvas.can_draw(), Err(RECORDING));
            assert_eq!(canvas.can_draw(), Ok(()));
            assert!(call("Canvas.record", vec![]).is_ok());
            assert!(call("Canvas.sprite", place(&[0.0, 0.0, 9.0, 9.0])).is_ok());
            assert!(call("Canvas.keep", vec![]).is_ok());
            canvas.release(IMAGE_RESOURCE, 0);
            assert_eq!(load(), Err(TOO_MANY));
            assert!(call("Canvas.layer", place(&[5.0, 5.0, 1.0])).is_ok());
            assert!(canvas.state.borrow().frame.images.contains_key(&0));
            assert!(call("Canvas.clear", vec![HostValue::Int(0)]).is_ok());
            canvas.release(LAYER_RESOURCE, 0);
            assert!(load().is_ok());
        });
    }

    /// Each kind of shape goes on while a part of it is on the screen.
    #[test]
    fn a_layer_leaves_out_what_is_off_the_screen() {
        let numbers = |list: &[f32]| list.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
        let box_of = |op, rest: &[u32]| {
            let mut words = vec![op];
            words.extend(numbers(&[0.0, 0.0, 10.0, 10.0]));
            words.extend(rest);
            words
        };
        let mut sprite = vec![SPRITE, 0, 8, 8, 0, 0, 8, 8];
        sprite.extend(&box_of(0, &[0, 0])[1..]);
        let mut polygon = vec![POLYGON, 0, 6];
        polygon.extend(numbers(&[0.0, 0.0, 10.0, 0.0, 0.0, 10.0]));
        let mut circle = vec![CIRCLE];
        circle.extend(numbers(&[5.0, 5.0, 5.0]));
        circle.push(0);
        let mut letters = Vec::new();
        text(&mut letters, [0.0, 10.0, 10.0, 0.0], 0, "x");
        let shapes = [
            box_of(RECT, &[0, 0]),
            box_of(LINE, &numbers(&[1.0, 0.0])),
            sprite,
            polygon,
            circle,
            letters,
        ];
        for shape in shapes {
            let layer = Layer::new(Frame::<()>::from(shape.clone()));
            for (x, y, shows) in [
                (0.0, 0.0, true),
                (-9.0, 0.0, true),
                (99.0, 199.0, true),
                (-60.0, 0.0, false),
                (150.0, 0.0, false),
                (0.0, -60.0, false),
                (0.0, 250.0, false),
            ] {
                let mut out: Frame = Frame::default();
                let screen = Some((100.0, 200.0));
                let scale = 1.0;
                assert!(layer.draw(
                    &mut out,
                    Place {
                        x,
                        y,
                        scale,
                        screen
                    }
                ));
                let want = if shows { shape.len() } else { 0 };
                assert_eq!(out.words.len(), want, "{} at {x}, {y}", shape[0]);
            }
        }
    }

    #[test]
    fn a_second_biggest_picture_is_refused_before_decode() {
        let fake = Fake::new((2048 << 12) | 2048);
        offered(Some(&fake), |_, call| {
            let name = || vec![HostValue::String("tiles.png".into())];
            assert_eq!(
                call("Canvas.load", name()),
                Ok(HostCall::Done(HostValue::Resource(0)))
            );
            assert_eq!(call("Canvas.load", name()), Err(TOO_MANY));
            assert_eq!(fake.pixels_calls.get(), 1);
        });
    }

    /// An adapter such as a page keeps the table for good, and gives the time.
    #[test]
    fn a_table_that_stays_waits_for_the_screen_an_event_and_the_time() {
        let glass: &'static Glass = Box::leak(Box::default());
        let canvas: &'static _ = Box::leak(Box::new(Canvas::new(glass, glass, None)));
        let calls: &'static Calls<'_> = Box::leak(Box::new(canvas.calls()));
        let functions: &'static [HostFunction<'_>] = Box::leak(Box::new(calls.functions()));
        let call = |key: &str, args| {
            let function = functions.iter().find(|function| function.key == key);
            match (function.unwrap().call)(args).unwrap() {
                HostCall::Pending(ticket) => ticket,
                done => panic!("{done:?}"),
            }
        };
        let wish = |frame, event: Option<u64>| {
            let event = event.map(Duration::from_millis);
            Some(Wish { frame, event })
        };

        let wait = call("Canvas.wait", vec![HostValue::Int(20)]);
        glass.now_ns.set(15 * MS);
        assert_eq!((canvas.wish(), canvas.over()), (wish(false, Some(5)), None));
        glass.now_ns.set(20 * MS);
        assert_eq!(canvas.over(), Some(Over::Done(wait)));

        let first = call("Canvas.present", vec![]);
        assert_eq!(canvas.wish(), wish(true, Some(0)));
        assert_eq!(canvas.over(), Some(Over::Done(first)));
        let second = call("Canvas.present", vec![]);
        let HostCall::Pending(idle) = canvas.when_idle().unwrap() else {
            panic!("it did not park");
        };
        let wait = call("Canvas.wait", vec![HostValue::Int(20)]);
        assert_eq!((canvas.wish(), canvas.over()), (wish(true, Some(20)), None));
        glass.event.set(true);
        assert_eq!(canvas.over(), Some(Over::Done(wait)));
        glass.next.take();
        assert_eq!(canvas.over(), Some(Over::Done(second)));
        assert_eq!(canvas.over(), None);
        glass.next.take();
        let (ticket, taken_back) = (idle, false);
        assert_eq!(canvas.over(), Some(Over::Idle { ticket, taken_back }));
        assert_eq!((canvas.wish(), canvas.over()), (None, None));

        let third = call("Canvas.present", vec![]);
        assert_eq!(canvas.over(), Some(Over::Done(third)));
        let HostCall::Pending(ticket) = canvas.when_idle().unwrap() else {
            panic!("it did not park");
        };
        canvas.take_back();
        assert_eq!(canvas.wish(), wish(true, Some(0)));
        let taken_back = true;
        assert_eq!(canvas.over(), Some(Over::Idle { ticket, taken_back }));
        assert!(!glass.frame_taken());

        glass.event.set(false);
        let ticket = call("Canvas.wait", vec![HostValue::Int(20)]);
        let outcome = None;
        calls.cancel()(HostCancel { ticket, outcome });
        assert_eq!(canvas.wish(), None);
        call("Canvas.wait", vec![HostValue::Int(20)]);
    }
}
