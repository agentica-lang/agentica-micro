//! The host modules `Canvas` (`canvas/src/canvas.agc`) and `AndroidCanvas`
//! (`canvas-android/src/canvas.agc`). Drawing writes
//! words into a list; `present` hands the list to the surface, and parks the
//! task to the next turn, or until the UI thread has taken the one before.
//! `wait` parks until there is an event.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::time::{Duration, Instant};

use micro_hosted::heap;
use micro_ports::{
    HostCall, HostFunction, HostNode, HostRegistry, HostReturn, HostTree, HostType, HostValue,
};

use crate::image::{Image, SIZE, TOO_MANY};
use crate::layer::{Layer, MAX_LAYER_WORDS, Place};
use crate::scene::Drawn;
use crate::surface::{Event, Frame, Surface, Wish};
use crate::tree::Tree;

/// The most words a frame may take; `Native.java` has the same limit.
pub const MAX_WORDS: usize = 1 << 18;

const CLEAR: u32 = 1;
pub const RECT: u32 = 2;
pub const CIRCLE: u32 = 3;
pub const LINE: u32 = 4;
pub const POLYGON: u32 = 5;
pub const TEXT: u32 = 6;
pub const SPRITE: u32 = 7;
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

/// The bridge to Java for `Canvas.load` (`Pictures.java`). `bounds`
/// reads only the header of the asset through `name` and gives its
/// size packed as `width << 12 | height`, each side at most 2048, or
/// -1 when there is no asset under `name`, -2 when it is not a PNG,
/// -4 when a side is past 2048 and -3 for any other failure.
/// `pixels` decodes the asset into `out`, which holds exactly the
/// pixels of the size `bounds` gave, and gives their count, or the
/// same refusals. Nothing is decoded before the size is known.
pub trait Pictures {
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

pub struct Canvas<'a> {
    surface: &'a Surface,
    pictures: Option<&'a dyn Pictures>,
    state: RefCell<State>,
    had_vulkan: Cell<bool>,
}

/// A parked call about the screen.
enum Asked {
    /// The frame, while the surface has no room for it.
    Present {
        held: Option<Frame>,
        until_taken: bool,
    },
    /// `vulkan(true)`, or `false` once a later `vulkan(false)` took it back.
    Vulkan(bool),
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
    sheets: BTreeMap<u32, Sheet>,
    next_sheet: u32,
    layers: BTreeMap<u32, Layer>,
    next_layer: u32,
    /// The frame, while `frame` is a layer that the program records.
    under: Option<Frame>,
    image_bytes: Arc<AtomicUsize>,
    /// The frame is a tree in place of shapes.
    tree: Option<Tree>,
    /// The version of the last tree; a run has each one once.
    version: i32,
    /// The last value that the run answered.
    heard: i32,
    next_ticket: u64,
    present_waits: bool,
    /// Served in order: only the first one may use the surface.
    asked: VecDeque<(u64, Asked)>,
    waiting: Option<Waiting>,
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

    fn ask(&mut self, asked: Asked) -> HostCall {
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
        self.insert(image)
    }

    fn insert(&mut self, image: Image) -> Call {
        let id = self.next_image;
        self.next_image = id.wrapping_add(1);
        self.images.insert(id, Arc::new(image));
        Ok(HostCall::Done(HostValue::Resource(id.into())))
    }

    /// `Canvas.load`: a PNG bundled as an asset, decoded by Java, as an
    /// image like `image` makes. The size is asked for and charged
    /// before a pixel is decoded, so a picture past the caps of
    /// `Image` is refused without being decoded.
    fn load(&mut self, args: &[HostValue], pictures: Option<&dyn Pictures>) -> Call {
        let [HostValue::String(name)] = args else {
            return Err(ARGUMENTS);
        };
        crate::sound::path(name)?;
        let Some(pictures) = pictures else {
            return Err(NO_PICTURES);
        };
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
        self.insert(image)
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

    /// `words` are those of the widgets that `tree` has already.
    fn start_tree(&mut self, args: &[HostValue], tree: Tree, words: &[u32]) -> Call {
        let [HostValue::Int(heard)] = args else {
            return Err(ARGUMENTS);
        };
        self.not_recording()?;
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

type Handler<'a> = &'a dyn Fn(Vec<HostValue>) -> Call;

fn with_registry<R>(
    calls: [Handler<'_>; 26],
    cancel: Option<&dyn Fn(micro_ports::HostCancel)>,
    body: impl FnOnce(HostRegistry<'_>) -> R,
) -> R {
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
        function("AndroidCanvas.tree", &[Int], Int, calls[11]),
        function("AndroidCanvas.same_tree", &[Int], Int, calls[12]),
        function(
            "AndroidCanvas.widget",
            &[Int, Int, Int, Int, HostType::List(&String)],
            Void,
            calls[13],
        ),
        function("Canvas.present", &[], Void, calls[14]),
        function("Canvas.wait", &[Int], Void, calls[15]),
        function("Canvas.event", &[], EVENT, calls[16]),
        function("AndroidCanvas.keyboard", &[Bool], Void, calls[17]),
        function("Canvas.load", &[String], IMAGE, calls[18]),
        function("AndroidCanvas.vulkan", &[Bool], Bool, calls[19]),
        function("Canvas.present_waits", &[Bool], Void, calls[20]),
        function(
            "Canvas.sheet",
            &[IMAGE, Int, Int, Int, Float, Float],
            SHEET,
            calls[21],
        ),
        function(
            "Canvas.cell",
            &[SHEET, Int, Float, Float, Float, Float, Int],
            Void,
            calls[22],
        ),
        function("Canvas.record", &[], Void, calls[23]),
        function("Canvas.keep", &[], LAYER, calls[24]),
        function(
            "Canvas.layer",
            &[LAYER, Float, Float, Float],
            Void,
            calls[25],
        ),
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
    with_registry([&no_screen; 26], None, body)
}

impl<'a> Canvas<'a> {
    pub fn new(surface: &'a Surface, pictures: Option<&'a dyn Pictures>) -> Self {
        Self {
            surface,
            pictures,
            state: RefCell::default(),
            had_vulkan: Cell::default(),
        }
    }

    /// `Scene` puts its meshes here, once `can_draw` let it.
    pub fn scene<R>(&self, op: impl FnOnce(&mut Option<Drawn>) -> R) -> R {
        op(&mut self.state.borrow_mut().frame.scene)
    }

    pub fn can_draw(&self) -> Result<(), &'static str> {
        let mut state = self.state.borrow_mut();
        state.not_recording()?;
        state.reserve(0)
    }

    fn load(&self, args: &[HostValue]) -> Call {
        self.state.borrow_mut().load(args, self.pictures)
    }

    fn present(&self) -> Call {
        let mut state = self.state.borrow_mut();
        state.not_recording()?;
        let presents = |(_, asked): &(_, Asked)| matches!(asked, Asked::Present { .. });
        if state.asked.iter().any(presents) {
            return Err(PRESENTING);
        }
        if state.tree.take().is_some_and(|tree| !tree.is_whole()) {
            state.frame.clear();
            return Err(NOT_WHOLE);
        }
        let frame = std::mem::take(&mut state.frame);
        state.frame.words.reserve(frame.words.len());
        let held = if state.asked.is_empty() {
            self.surface.present(frame)
        } else {
            Some(frame)
        };
        let until_taken = state.present_waits;
        // Also with the frame in its place: a turn has to end for the other
        // tasks to run and for the images dropped in it to go away.
        Ok(state.ask(Asked::Present { held, until_taken }))
    }

    /// The renderer must not meet a frame drawn before the program asked for
    /// it, such as one that only the Java painter draws.
    fn vulkan(&self, args: &[HostValue]) -> Call {
        let [HostValue::Bool(on)] = args else {
            return Err(ARGUMENTS);
        };
        let mut state = self.state.borrow_mut();
        if *on && !(state.asked.is_empty() && self.surface.frame_taken()) {
            return Ok(state.ask(Asked::Vulkan(true)));
        }
        for (_, asked) in &mut state.asked {
            if let Asked::Vulkan(wanted) = asked {
                *wanted = false;
            }
        }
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
        let asked = state.asked.front().map(|(_, asked)| asked);
        let event = match asked {
            Some(
                Asked::Vulkan(false)
                | Asked::Present {
                    held: None,
                    until_taken: false,
                },
            ) => Some(Instant::now()),
            _ => state.waiting.as_ref().map(|wait| wait.until),
        };
        let frame = asked.is_some();
        (frame || event.is_some()).then_some(Wish { frame, event })
    }

    /// The ticket of a parked call that is over, and what it returns.
    pub fn over(&self) -> Option<(u64, HostValue)> {
        let mut state = self.state.borrow_mut();
        if let Some((ticket, asked)) = state.asked.front_mut() {
            let ticket = *ticket;
            let value = match asked {
                Asked::Present { held, until_taken } => {
                    *held = held.take().and_then(|frame| self.surface.present(frame));
                    let over = held.is_none() && (!*until_taken || self.surface.frame_taken());
                    over.then_some(HostValue::Void)
                }
                Asked::Vulkan(false) => Some(HostValue::Bool(false)),
                Asked::Vulkan(true) => self.surface.frame_taken().then(|| self.turn_vulkan(true)),
            };
            if let Some(value) = value {
                state.asked.pop_front();
                return Some((ticket, value));
            }
        }
        let over = state
            .waiting
            .take_if(|wait| Instant::now() >= wait.until || self.surface.has_event());
        over.map(|wait| (wait.ticket, HostValue::Void))
    }

    /// Forgets an image that the program has dropped; a frame that shows it,
    /// a sheet of it and a layer with it keep it.
    pub fn release(&self, id: u64) {
        self.state.borrow_mut().images.remove(&(id as u32));
    }

    pub fn release_sheet(&self, id: u64) {
        self.state.borrow_mut().sheets.remove(&(id as u32));
    }

    pub fn release_layer(&self, id: u64) {
        self.state.borrow_mut().layers.remove(&(id as u32));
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
                state.not_recording()?;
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
        let load = |args: Vec<HostValue>| heap::host_io(|| self.load(&args));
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
        let vulkan = |args: Vec<HostValue>| heap::host_io(|| self.vulkan(&args));
        let present_waits = |args: Vec<HostValue>| {
            let [HostValue::Bool(on)] = args[..] else {
                return Err(ARGUMENTS);
            };
            self.state.borrow_mut().present_waits = on;
            Ok(HostCall::Done(HostValue::Void))
        };
        let sheet = |args: Vec<HostValue>| draw(&|state| state.sheet(&args));
        let cell = |args: Vec<HostValue>| {
            let screen = self.surface.full_size();
            draw(&|state| state.cell(&args, screen))
        };
        let record = |_: Vec<HostValue>| draw(&|state| state.record());
        let keep = |_: Vec<HostValue>| draw(&|state| state.keep());
        let layer = |args: Vec<HostValue>| {
            let screen = self.surface.full_size();
            draw(&|state| state.layer(&args, screen))
        };
        let cancel = |cancel: micro_ports::HostCancel| {
            let mut state = self.state.borrow_mut();
            state.asked.retain(|(ticket, _)| *ticket != cancel.ticket);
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
                &load,
                &vulkan,
                &present_waits,
                &sheet,
                &cell,
                &record,
                &keep,
                &layer,
            ],
            Some(&cancel),
            body,
        )
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;
    use crate::surface::Taken;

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
            if self.fail_pixels != 0 {
                return self.fail_pixels;
            }
            out.fill(self.fill);
            let count = out.len() as i32;
            if self.short { count - 1 } else { count }
        }
    }

    /// Runs `body` with the registry over `pictures`, a caller by key,
    /// and the surface the frames land on.
    fn offered(
        pictures: Option<&Fake>,
        body: impl FnOnce(&Surface, &dyn Fn(&str, Vec<HostValue>) -> Call),
    ) {
        let surface = Surface::new();
        let canvas = Canvas::new(&surface, pictures.map(|fake| fake as &dyn Pictures));
        canvas.with_functions(|registry| {
            let call = |key: &str, args: Vec<HostValue>| {
                let function = registry
                    .functions()
                    .iter()
                    .find(|function| function.key == key)
                    .unwrap();
                (function.call)(args)
            };
            body(&surface, &call);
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
        offered(Some(&fake), |surface, call| {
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
            let Taken::Frame(frame) = surface.take() else {
                panic!("the frame was not presented");
            };
            let image = frame.images.get(&0).unwrap();
            assert_eq!(image.columns, 2);
            assert_eq!(image.rows(), 2);
            assert_eq!(fake.pixels_calls.get(), 1);
        });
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
        let surface = Surface::new();
        let canvas = Canvas::new(&surface, Some(&Distinct as &dyn Pictures));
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

    /// The committed fixture (`fixtures/android/tiles.agc` over
    /// `assets/tiles.png`, 64x48) runs over the bridge: the atlas is
    /// loaded once and its ten filled cells draw as sprites.
    #[test]
    fn the_tiles_fixture_runs_over_the_bridge() {
        use std::sync::{Arc, Mutex};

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

    #[test]
    fn a_layer_holds_its_images_and_takes_no_scene() {
        let fake = Fake::new((2048 << 12) | 2048);
        let surface = Surface::new();
        surface.resize(400.0, 800.0, 800.0);
        let canvas = Canvas::new(&surface, Some(&fake as &dyn Pictures));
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
            canvas.release(0);
            assert_eq!(load(), Err(TOO_MANY));
            assert!(call("Canvas.layer", place(&[5.0, 5.0, 1.0])).is_ok());
            assert!(canvas.state.borrow().frame.images.contains_key(&0));
            assert!(call("Canvas.clear", vec![HostValue::Int(0)]).is_ok());
            canvas.release_layer(0);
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
            let layer = Layer::new(Frame::from(shape.clone()));
            for (x, y, shows) in [
                (0.0, 0.0, true),
                (-9.0, 0.0, true),
                (99.0, 199.0, true),
                (-60.0, 0.0, false),
                (150.0, 0.0, false),
                (0.0, -60.0, false),
                (0.0, 250.0, false),
            ] {
                let mut out = Frame::default();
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
}
