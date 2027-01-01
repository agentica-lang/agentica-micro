//! The pure half of the painters with a GPU, Vulkan on Android and iOS, and
//! WebGPU or WebGL2 in the browser: a frame's words (`frame.rs`, read as
//! `Frame.java` reads them) become one batch of quads, grouped into runs by the
//! texture they sample. There is no call of a GPU and no `unsafe` here, so
//! every shape — and the texture cache's bookkeeping — is tested on the host.
//! On Android a frame with anything this refuses (`Batch::unsupported`) is left
//! for the Java painter untouched; a page and iOS have no other one
//! (`Refused`).
//!
//! A circle, a line and a rounded rect are the same box with round
//! corners, whose edge `canvas.frag` works out for each pixel. A shape
//! samples no texture, so it stays in the run of the sprites around it. That
//! work for each pixel is too much for one that takes much of the screen: what
//! such a shape covers whole is a `Part` drawn apart, by `plain.frag`.
//! The words are those that `canvas.rs` wrote, `MAX_WORDS` at most, so index
//! arithmetic on their counts holds with a `usize` of 32 bits too.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::frame::{CIRCLE, CLEAR, Frame, LINE, POLYGON, RECT, SPRITE, TEXT, TREE};
use crate::image::Image;
use crate::letters::{self, Letters, Measure, Pen, Unwritten, Written};

/// The most points one polygon may take to the ear clip. The clip
/// scans the remaining points for every candidate ear, so its
/// work grows with the cube of the point count: past this bound
/// the polygon is refused at once, instead of a thread kept busy
/// triangulating. The clip also
/// carries a work budget (see `triangulate`), so no legal-sized
/// polygon can wedge it either.
const MAX_POLYGON_POINTS: usize = 2048;

/// Polygons up to this many points also get an O(n²)
/// segment-crossing check before the clip. Past it the check is
/// skipped to bound the work, and a crossed polygon may fill
/// differently here than in Java (see `targets.md`).
const CROSS_CHECK_MAX: usize = 512;

/// How many textures the GPU cache holds at most, and their bytes: more
/// than all the images of a program may take (`image.rs`).
pub const MAX_TEXTURES: usize = 1024;
const MAX_TEXTURE_BYTES: usize = 24 * 1024 * 1024;

/// From how many pixels on the plain part of a shape is drawn apart, if as many
/// may be on the screen. Fewer save less than the change of pipeline costs.
const LARGE: f32 = 40_000.0;

/// How far the screen is turned from the panel. A swapchain made for a
/// turn holds images with the sides of the panel, drawn turned: Android
/// shows them as they are, and stretches one of any other size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Turn {
    None,
    Quarter,
    Half,
    ThreeQuarters,
}

impl Turn {
    /// Reads a `VkSurfaceTransformFlagBitsKHR`. The mirrored ones, not
    /// expected from a phone, are not supported: their frames look wrong.
    pub fn of(transform: u32) -> Self {
        match transform {
            0x2 => Self::Quarter,
            0x4 => Self::Half,
            0x8 => Self::ThreeQuarters,
            _ => Self::None,
        }
    }

    /// The sides of the image that holds a window of these sides.
    pub fn image(self, [width, height]: [u32; 2]) -> [u32; 2] {
        match self {
            Self::None | Self::Half => [width, height],
            Self::Quarter | Self::ThreeQuarters => [height, width],
        }
    }

    /// Where a clip position of the window falls in that image.
    pub fn place(self, [x, y]: [f32; 2]) -> [f32; 2] {
        match self {
            Self::None => [x, y],
            Self::Quarter => [-y, x],
            Self::Half => [-x, -y],
            Self::ThreeQuarters => [y, -x],
        }
    }
}

/// One quad, as `canvas.vert` reads it.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Quad {
    /// Clip positions, clockwise from the top left one. A triangle has
    /// its last point twice.
    pub corners: [[f32; 2]; 4],
    /// A sprite: the uv of the top left corner and of the bottom right
    /// one. A shape: `FLAT`, or half of its sides and its radius in
    /// pixels, then -1.
    pub detail: [f32; 4],
    /// Red, green, blue and alpha.
    pub color: [u8; 4],
}

impl Quad {
    pub const SIZE: usize = std::mem::size_of::<Self>();
    /// Fills all of its corners.
    const FLAT: [f32; 4] = [0.0, 0.0, 0.0, -1.0];
}

const _: () = {
    assert!(std::mem::size_of::<Quad>() == 52);
    assert!(std::mem::offset_of!(Quad, detail) == 32);
    assert!(std::mem::offset_of!(Quad, color) == 48);
};

/// Where a frame is drawn.
#[derive(Debug, Clone, Copy)]
pub struct Area {
    /// The sides that the program sees.
    pub dp: [f32; 2],
    /// Pixels in a dp.
    pub density: f32,
    pub turn: Turn,
}

impl Area {
    fn clip(&self, [x, y]: [f32; 2]) -> [f32; 2] {
        self.turn
            .place([2.0 * x / self.dp[0] - 1.0, 2.0 * y / self.dp[1] - 1.0])
    }

    /// How many pixels of the screen the bounds of these clip positions have.
    fn pixels(&self, corners: [[f32; 2]; 4]) -> f32 {
        let side = |axis: usize| {
            let on_screen = corners.map(|corner| corner[axis].clamp(-1.0, 1.0));
            on_screen.iter().copied().fold(-1.0, f32::max)
                - on_screen.iter().copied().fold(1.0, f32::min)
        };
        let [across, down] = self.dp.map(|side| side * self.density / 2.0);
        side(0) * side(1) * across * down
    }
}

/// Which image a sprite samples: the id the program holds it by,
/// the token minted when that `Image` was built (monotonic and
/// never reused, so an id reused by a later run — or a new image
/// at a freed image's address — can never hit an earlier run's
/// texture), and the image's sides. The renderer's cache is
/// keyed by this.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct TextureKey {
    pub id: u32,
    pub token: u64,
    pub columns: u32,
    pub rows: u32,
}

impl TextureKey {
    fn of(id: u32, image: &Image) -> Self {
        Self {
            id,
            token: image.token(),
            columns: image.columns as u32,
            rows: image.rows() as u32,
        }
    }

    /// The cache key of the 1x1 white texture, bound for a run with no sprite.
    pub const WHITE: Self = Self {
        id: u32::MAX,
        token: 0,
        columns: 1,
        rows: 1,
    };

    /// The key of the image with the texts, which is not in the cache.
    pub const LETTERS: Self = Self {
        id: u32::MAX,
        token: 1,
        columns: letters::COLUMNS as u32,
        rows: letters::ROWS as u32,
    };

    fn bytes(self) -> usize {
        (self.columns as usize)
            .saturating_mul(self.rows as usize)
            .saturating_mul(4)
    }
}

/// What a GPU does not draw. The renderer of Android leaves that one
/// frame to the Java painter; a page and iOS leave the shape out (`Refused`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Unsupported {
    /// A widget tree word.
    Tree,
    /// A word no painter reads.
    Unknown(u32),
    /// The words run out, or the size is no size.
    Truncated,
    /// A polygon the ear clip cannot triangulate (it crosses
    /// itself): the Java path fills it its own way.
    Polygon,
    /// A sprite names an image the frame does not hold.
    ImageMissing,
    /// Any clear whose alpha is not `0xFF`. The Java painter
    /// blends a translucent clear over what is already on the
    /// screen (the previous frame, for an opening clear); a
    /// render pass clear replaces it, so such a frame is the
    /// Java painter's whole. Opaque clears draw here.
    TranslucentClear,
    /// The image has no room now for all the texts of the frame.
    Texts,
    /// A text is larger than the image, or Java did not write it.
    Text,
}

/// What a run draws of its quads.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Part {
    Whole,
    /// All of a large quad that has one color.
    Plain,
    /// The middle of a large box with round corners, away from its edges.
    Middle,
    /// The rest of that box.
    Rim,
}

impl Part {
    /// The first vertex and how many, of `canvas.vert` for `Whole` and of
    /// `large.vert` for the others.
    pub fn vertices(self) -> (u32, u32) {
        match self {
            Self::Whole | Self::Plain => (0, 6),
            Self::Middle => (6, 6),
            Self::Rim => (12, 24),
        }
    }

    /// Whether `plain.frag` draws it, which reads no texture.
    pub fn plain(self) -> bool {
        matches!(self, Self::Plain | Self::Middle)
    }
}

/// A run of quads whose sprites sample one texture (`None`: it has none).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawRun {
    pub first: u32,
    pub count: u32,
    pub texture: Option<TextureKey>,
    pub part: Part,
}

/// What one frame decodes to, in dp mapped to clip space.
#[derive(Debug, Default, PartialEq)]
pub struct Batch {
    pub clear: [f32; 4],
    pub quads: Vec<Quad>,
    pub runs: Vec<DrawRun>,
    /// What ended the frame before its last word.
    pub unsupported: Option<Unsupported>,
    /// Each kind of what `Refused::IsLeftOut` left out.
    pub left_out: Vec<Unsupported>,
}

/// What `decode` does with a polygon or a text that it cannot draw, and with a
/// translucent clear. A tree, an image that is not there, and words that end
/// too soon or that nobody knows end the frame in both cases.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Refused {
    /// The frame ends there: another painter draws all of it.
    EndsFrame,
    /// Only that shape is left out, as there is no other painter, and the
    /// clear is drawn over what the frame has.
    IsLeftOut,
}

impl Batch {
    /// Notes the refusal, and says whether the frame goes on.
    fn refuse(&mut self, why: Unsupported, refused: Refused) -> bool {
        match refused {
            Refused::EndsFrame => self.unsupported = Some(why),
            Refused::IsLeftOut if self.left_out.contains(&why) => {}
            Refused::IsLeftOut => self.left_out.push(why),
        }
        refused == Refused::IsLeftOut
    }

    /// The images the runs sample. Stops as soon as the count passes
    /// `MAX_TEXTURES`: the caller refuses such a frame before evicting
    /// anything, so counting further would only lengthen what it then throws
    /// away.
    pub fn texture_keys(&self) -> BTreeSet<TextureKey> {
        let mut keys = BTreeSet::new();
        for run in &self.runs {
            if let Some(key) = run.texture
                && key != TextureKey::LETTERS
                && keys.insert(key)
                && keys.len() > MAX_TEXTURES
            {
                break;
            }
        }
        keys
    }
}

fn color(word: u32) -> [f32; 4] {
    let channel = |shift: u32| ((word >> shift) & 0xff) as f32 / 255.0;
    [channel(16), channel(8), channel(0), channel(24)]
}

fn channels(word: u32) -> [u8; 4] {
    let [alpha, red, green, blue] = word.to_be_bytes();
    [red, green, blue, alpha]
}

fn number(word: u32) -> f32 {
    f32::from_bits(word)
}

fn finite(values: &[f32]) -> bool {
    values.iter().all(|value| value.is_finite())
}

/// Accumulates quads, closing a run only when a sprite samples another
/// texture than the ones before it: the draw order is the frame's own.
struct Builder {
    screen: Area,
    quads: Vec<Quad>,
    runs: Vec<DrawRun>,
    texture: Option<TextureKey>,
    start: usize,
}

impl Builder {
    fn new(screen: Area) -> Self {
        Self {
            screen,
            quads: Vec::new(),
            runs: Vec::new(),
            texture: None,
            start: 0,
        }
    }

    fn restart(&mut self) {
        self.quads.clear();
        self.runs.clear();
        self.texture = None;
        self.start = 0;
    }

    fn sample(&mut self, texture: TextureKey) {
        if self.texture.is_some_and(|other| other != texture) {
            self.close();
        }
        self.texture = Some(texture);
    }

    fn close(&mut self) {
        self.close_as(&[Part::Whole]);
    }

    /// Closes the run with the parts of its quads to draw.
    fn close_as(&mut self, parts: &[Part]) {
        let end = self.quads.len();
        if end > self.start {
            self.runs.extend(parts.iter().map(|part| DrawRun {
                first: self.start as u32,
                count: (end - self.start) as u32,
                texture: self.texture,
                part: *part,
            }));
        }
        self.start = end;
    }

    /// The corners are in dp. A shape so large that its numbers overflow is
    /// not drawn.
    fn quad(&mut self, corners: [[f32; 2]; 4], detail: [f32; 4], color: [u8; 4]) {
        let mut parts = self.parts(corners, detail);
        let corners = corners.map(|corner| self.screen.clip(corner));
        if !parts.is_empty() && self.screen.pixels(corners) < LARGE {
            parts = &[];
        }
        if finite(corners.as_flattened()) && finite(&detail) {
            if !parts.is_empty() {
                self.close();
                self.texture = None;
            }
            self.quads.push(Quad {
                corners,
                detail,
                color,
            });
            if !parts.is_empty() {
                self.close_as(parts);
            }
        }
    }

    /// The runs of its own that a shape takes: none when it is small, or a
    /// sprite.
    fn parts(&self, [a, b, c, d]: [[f32; 2]; 4], detail: [f32; 4]) -> &'static [Part] {
        let [x, y, radius, kind] = detail;
        if kind >= 0.0 {
            return &[];
        }
        if radius > 0.0 {
            // As `large.vert`.
            let [x, y] = [x, y].map(|half| half - 0.2929 * radius - 1.0);
            let large = x > 0.0 && y > 0.0 && 4.0 * x * y >= LARGE;
            return if large {
                &[Part::Middle, Part::Rim]
            } else {
                &[]
            };
        }
        let across = (c[0] - a[0]) * (d[1] - b[1]) - (c[1] - a[1]) * (d[0] - b[0]);
        let pixels = across.abs() / 2.0 * self.screen.density.powi(2);
        if pixels >= LARGE { &[Part::Plain] } else { &[] }
    }

    /// The box around `centre` with half sides `half` and round corners,
    /// its first side along `axis`, of length 1. All in dp.
    fn round(
        &mut self,
        centre: [f32; 2],
        axis: [f32; 2],
        half: [f32; 2],
        radius: f32,
        color: [u8; 4],
    ) {
        let density = self.screen.density;
        let [along, across] = half.map(|side| side + 0.5 / density);
        let corner = |right: f32, down: f32| {
            [
                centre[0] + right * along * axis[0] - down * across * axis[1],
                centre[1] + right * along * axis[1] + down * across * axis[0],
            ]
        };
        self.quad(
            [
                corner(-1.0, -1.0),
                corner(1.0, -1.0),
                corner(1.0, 1.0),
                corner(-1.0, 1.0),
            ],
            [half[0] * density, half[1] * density, radius * density, -1.0],
            color,
        );
    }
}

fn rect(out: &mut Builder, [x, y, w, h]: [f32; 4], radius: f32, color: [u8; 4]) {
    // A NaN radius takes the plain path, like a dead one.
    if radius > 0.0 {
        let half = [w / 2.0, h / 2.0];
        let radius = radius.min(half[0]).min(half[1]);
        out.round([x + half[0], y + half[1]], [1.0, 0.0], half, radius, color);
        return;
    }
    let corners = [[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
    out.quad(corners, Quad::FLAT, color);
}

/// With round ends, as the Java painter strokes: a dot when they meet.
fn line(out: &mut Builder, [x1, y1, x2, y2]: [f32; 4], width: f32, color: [u8; 4]) {
    let (dx, dy) = (x2 - x1, y2 - y1);
    let length = dx.hypot(dy);
    let axis = if length > 0.0 {
        [dx / length, dy / length]
    } else {
        [1.0, 0.0]
    };
    let radius = width / 2.0;
    out.round(
        [x1 + dx / 2.0, y1 + dy / 2.0],
        axis,
        [length / 2.0 + radius, radius],
        radius,
        color,
    );
}

/// Whether the source rect lies in a `columns` by `rows` image.
/// The sums are not made, so a rect whose origin plus size would
/// overflow is refused, not wrapped (as `Painter.inside`).
fn inside(src: [i32; 4], columns: i32, rows: i32) -> bool {
    let [x, y, w, h] = src;
    x >= 0
        && y >= 0
        && w > 0
        && h > 0
        && w <= columns
        && h <= rows
        && x <= columns - w
        && y <= rows - h
}

/// Turns `corner` clockwise (the screen's own way, y down) about
/// `centre` by `degrees`.
fn turn(corner: [f32; 2], centre: [f32; 2], degrees: f32) -> [f32; 2] {
    let radians = degrees.to_radians();
    let (sin, cos) = radians.sin_cos();
    let (dx, dy) = (corner[0] - centre[0], corner[1] - centre[1]);
    [
        centre[0] + dx * cos - dy * sin,
        centre[1] + dx * sin + dy * cos,
    ]
}

fn sprite(out: &mut Builder, place: [f32; 4], uvs: [f32; 4], rotation: f32, tint: [u8; 4]) {
    let [x, y, w, h] = place;
    // With a negative `w` the drawn bounds are `[x, x - w]`, so
    // the centre uses the absolute size either way (as the
    // painter's). The corners carry their uvs with them, which
    // is what mirrors a negative width.
    let centre = [x + w.abs() / 2.0, y + h.abs() / 2.0];
    let x = if w < 0.0 { x - w } else { x };
    let mut corners = [[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
    if rotation != 0.0 {
        corners = corners.map(|corner| turn(corner, centre, rotation));
    }
    out.quad(corners, uvs, tint);
}

/// The parts of a text that are written apart: each digit, so that a counter
/// needs nothing new, and what is between them. A text with letters that may
/// join or go from right to left is one part.
fn parts(text: &str) -> impl Iterator<Item = &str> {
    let whole = text.chars().any(|letter| letter >= '\u{300}');
    let digit = |letter: char| letter.is_ascii_digit();
    let mut rest = text;
    std::iter::from_fn(move || {
        let end = match rest.find(digit) {
            Some(0) if !whole => 1,
            Some(at) if !whole => at,
            _ => rest.len(),
        };
        let (part, after) = rest.split_at(end);
        rest = after;
        (!part.is_empty()).then_some(part)
    })
}

/// A text as Java draws it, but with each part from a whole pixel on: `anchor`
/// is how much of the text is before `x`, and `y` its baseline.
fn text(out: &mut Builder, [x, y, anchor]: [f32; 3], parts: &[Written], color: u32) {
    let density = out.screen.density;
    let advance: f32 = parts.iter().map(|part| part.measure.advance).sum();
    let mut start = x * density - advance * anchor;
    let base = (y * density).round();
    for part in parts {
        let Measure {
            left,
            top,
            width,
            height,
            advance,
        } = part.measure;
        let (x, y) = (start.round() + left as f32, base + top as f32);
        start += advance;
        if width == 0 || height == 0 {
            continue;
        }
        let (w, h) = (width as f32, height as f32);
        let corners = [[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
        let [u, v] = part.at.map(|at| at as f32);
        let (columns, rows) = (letters::COLUMNS as f32, letters::ROWS as f32);
        let mut tint = channels(color);
        if part.colored {
            tint[..3].fill(0xFF);
        }
        out.sample(TextureKey::LETTERS);
        out.quad(
            corners.map(|corner| corner.map(|side| side / density)),
            [u / columns, v / rows, (u + w) / columns, (v + h) / rows],
            tint,
        );
    }
}

fn cross(a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> f32 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

fn in_triangle(p: [f32; 2], a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> Option<bool> {
    let (s1, s2, s3) = (cross(a, b, p), cross(b, c, p), cross(c, a, p));
    if !s1.is_finite() || !s2.is_finite() || !s3.is_finite() {
        return None;
    }
    Some(s1 >= 0.0 && s2 >= 0.0 && s3 >= 0.0)
}

/// Whether two non-adjacent edges of the polygon cross properly
/// (touching at a shared endpoint does not count).
fn crossed(points: &[[f32; 2]]) -> bool {
    let n = points.len();
    let straddles = |a: [f32; 2], b: [f32; 2], c: [f32; 2], d: [f32; 2]| {
        let (s1, s2) = (cross(a, b, c), cross(a, b, d));
        s1 != 0.0 && s2 != 0.0 && (s1 > 0.0) != (s2 > 0.0)
    };
    for i in 0..n {
        let (a, b) = (points[i], points[(i + 1) % n]);
        for j in i + 1..n {
            if j == i + 1 || (i == 0 && j == n - 1) {
                continue;
            }
            let (c, d) = (points[j], points[(j + 1) % n]);
            if straddles(a, b, c, d) && straddles(c, d, a, b) {
                return true;
            }
        }
    }
    false
}

/// Ear-clips a simple polygon into triangles over its points.
/// `None` when no ear is ever found (the polygon crosses itself),
/// when its edges cross (checked up to `CROSS_CHECK_MAX` points),
/// when it has more than `MAX_POLYGON_POINTS` points, or when the
/// work budget runs out; `Some` empty for a polygon of no area.
/// Consecutive duplicates and points collinear between their
/// neighbours go first, since neither can be an ear's vertex and
/// both can stall the clip. The budget is spent one unit per
/// point tested against a candidate ear, on top of the point
/// cap, so no legal-sized polygon keeps the render thread busy:
/// past the budget this answers `None` and the frame is Java's.
fn triangulate(points_in: &[[f32; 2]]) -> Option<Vec<[[f32; 2]; 3]>> {
    if points_in.len() > MAX_POLYGON_POINTS {
        return None;
    }
    let mut points: Vec<[f32; 2]> = Vec::new();
    for point in points_in {
        if points.last() != Some(point) {
            points.push(*point);
        }
    }
    if points.first() == points.last() && points.len() > 1 {
        points.pop();
    }
    loop {
        if points.len() < 3 {
            break;
        }
        let mut dropped = None;
        for i in 0..points.len() {
            let (prev, cur, next) = (
                points[(i + points.len() - 1) % points.len()],
                points[i],
                points[(i + 1) % points.len()],
            );
            // Collinear and between its neighbours: it adds no area.
            // A cross or dot that overflowed to infinity proves
            // nothing about either: the clip gives up (Java's).
            let turn = cross(prev, cur, next);
            let between =
                (cur[0] - prev[0]) * (cur[0] - next[0]) + (cur[1] - prev[1]) * (cur[1] - next[1]);
            if !turn.is_finite() || !between.is_finite() {
                return None;
            }
            if turn == 0.0 && between <= 0.0 {
                dropped = Some(i);
                break;
            }
        }
        match dropped {
            Some(i) => {
                points.remove(i);
            }
            None => break,
        }
    }
    if points.len() < 3 {
        return Some(Vec::new());
    }
    if points.len() <= CROSS_CHECK_MAX && crossed(&points) {
        return None;
    }
    let mut area2 = 0.0;
    for i in 0..points.len() {
        let a = points[i];
        let b = points[(i + 1) % points.len()];
        area2 += a[0] * b[1] - b[0] * a[1];
    }
    if !area2.is_finite() {
        return None;
    }
    if area2 == 0.0 {
        // Four or more points of no area cross themselves (the
        // collinear cases left above as fewer than three points).
        return if points.len() >= 4 {
            None
        } else {
            Some(Vec::new())
        };
    }
    if area2 < 0.0 {
        points.reverse();
    }
    let mut order: Vec<usize> = (0..points.len()).collect();
    let mut triangles = Vec::with_capacity(points.len() - 2);
    // Spent inside the blocked scan below, not once per ear: a
    // convex polygon needs ~n²/2 tests (one scan per removal),
    // so 8n² leaves ample room for honest work while a hostile
    // concave one runs out and falls back instead of wedging.
    let mut work = points
        .len()
        .saturating_mul(points.len())
        .saturating_mul(8)
        .saturating_add(64);
    while order.len() > 3 {
        let mut ear = None;
        for i in 0..order.len() {
            let (ia, ib, ic) = (
                order[(i + order.len() - 1) % order.len()],
                order[i],
                order[(i + 1) % order.len()],
            );
            let (a, b, c) = (points[ia], points[ib], points[ic]);
            let turn = cross(a, b, c);
            if !turn.is_finite() {
                return None;
            }
            if turn <= 0.0 {
                continue;
            }
            let mut blocked = false;
            for &j in &order {
                if j == ia || j == ib || j == ic {
                    continue;
                }
                if work == 0 {
                    return None;
                }
                work -= 1;
                if in_triangle(points[j], a, b, c)? {
                    blocked = true;
                    break;
                }
            }
            if !blocked {
                ear = Some((i, [ia, ib, ic]));
                break;
            }
        }
        let (at, tri) = ear?;
        triangles.push([points[tri[0]], points[tri[1]], points[tri[2]]]);
        order.remove(at);
    }
    triangles.push([points[order[0]], points[order[1]], points[order[2]]]);
    Some(triangles)
}

/// Decodes one frame into a batch the renderer can draw, or says
/// why it is Java's frame instead (kept, with what came before it,
/// for the caller to leave untouched). Depths that draw nothing —
/// a dead size, a non-finite coordinate — skip their shape only,
/// as the Java painter draws nothing for them either. `write` gives the place
/// of a text of a size in pixels and a color.
pub fn decode<S>(
    frame: &Frame<S>,
    screen: Area,
    refused: Refused,
    mut write: impl FnMut(&str, f32, u32) -> Result<Written, Unwritten>,
) -> Batch {
    let dp = screen.dp;
    let words = &frame.words;
    let mut batch = Batch {
        clear: [0.0, 0.0, 0.0, 1.0],
        ..Batch::default()
    };
    if !(dp[0] > 0.0 && dp[1] > 0.0 && dp[0].is_finite() && dp[1].is_finite()) {
        batch.unsupported = Some(Unsupported::Truncated);
        return batch;
    }
    let mut out = Builder::new(screen);
    let mut bytes = Vec::new();
    let mut written = Vec::new();
    let word = |at: usize| words.get(at).copied();
    let mut at = 0;
    'words: while let Some(op) = word(at) {
        match op {
            CLEAR => {
                let Some(c) = word(at + 1) else {
                    batch.unsupported = Some(Unsupported::Truncated);
                    break 'words;
                };
                if c >> 24 != 0xFF {
                    if refused == Refused::EndsFrame {
                        batch.unsupported = Some(Unsupported::TranslucentClear);
                        break 'words;
                    }
                    rect(&mut out, [0.0, 0.0, dp[0], dp[1]], 0.0, channels(c));
                } else {
                    batch.clear = color(c);
                    out.restart();
                }
                at += 2;
            }
            RECT => {
                let (Some(x), Some(y), Some(w), Some(h), Some(r), Some(c)) = (
                    word(at + 1),
                    word(at + 2),
                    word(at + 3),
                    word(at + 4),
                    word(at + 5),
                    word(at + 6),
                ) else {
                    batch.unsupported = Some(Unsupported::Truncated);
                    break 'words;
                };
                let (x, y, w, h, r) = (number(x), number(y), number(w), number(h), number(r));
                if finite(&[x, y, w, h]) && w > 0.0 && h > 0.0 {
                    let radius = if r.is_finite() { r } else { 0.0 };
                    rect(&mut out, [x, y, w, h], radius, channels(c));
                }
                at += 7;
            }
            CIRCLE => {
                let (Some(x), Some(y), Some(r), Some(c)) =
                    (word(at + 1), word(at + 2), word(at + 3), word(at + 4))
                else {
                    batch.unsupported = Some(Unsupported::Truncated);
                    break 'words;
                };
                let (x, y, r) = (number(x), number(y), number(r));
                if finite(&[x, y, r]) && r > 0.0 {
                    out.round([x, y], [1.0, 0.0], [r, r], r, channels(c));
                }
                at += 5;
            }
            LINE => {
                let (Some(x1), Some(y1), Some(x2), Some(y2), Some(w), Some(c)) = (
                    word(at + 1),
                    word(at + 2),
                    word(at + 3),
                    word(at + 4),
                    word(at + 5),
                    word(at + 6),
                ) else {
                    batch.unsupported = Some(Unsupported::Truncated);
                    break 'words;
                };
                let values = [number(x1), number(y1), number(x2), number(y2), number(w)];
                if finite(&values) && values[4] > 0.0 {
                    let [x1, y1, x2, y2, w] = values;
                    line(&mut out, [x1, y1, x2, y2], w, channels(c));
                }
                at += 7;
            }
            POLYGON => {
                let (Some(c), Some(count)) = (word(at + 1), word(at + 2)) else {
                    batch.unsupported = Some(Unsupported::Truncated);
                    break 'words;
                };
                let count = count as usize;
                if count < 6 || !count.is_multiple_of(2) {
                    batch.unsupported = Some(Unsupported::Polygon);
                    break 'words;
                }
                let Some(raw) = words.get(at + 3..at + 3 + count) else {
                    batch.unsupported = Some(Unsupported::Truncated);
                    break 'words;
                };
                if count / 2 > MAX_POLYGON_POINTS {
                    if !batch.refuse(Unsupported::Polygon, refused) {
                        break 'words;
                    }
                    at += 3 + count;
                    continue 'words;
                }
                let points: Vec<[f32; 2]> = raw
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|pair| [number(pair[0]), number(pair[1])])
                    .collect();
                if !points.iter().flatten().all(|value| value.is_finite()) {
                    at += 3 + count;
                    continue 'words;
                }
                match triangulate(&points) {
                    Some(triangles) => {
                        for [a, b, last] in triangles {
                            out.quad([a, b, last, last], Quad::FLAT, channels(c));
                        }
                    }
                    None => {
                        if !batch.refuse(Unsupported::Polygon, refused) {
                            break 'words;
                        }
                    }
                }
                at += 3 + count;
            }
            TEXT => {
                // x, y, size, anchor, color, then a length and its bytes.
                let (Some(x), Some(y), Some(size), Some(anchor), Some(c), Some(len)) = (
                    word(at + 1),
                    word(at + 2),
                    word(at + 3),
                    word(at + 4),
                    word(at + 5),
                    word(at + 6),
                ) else {
                    batch.unsupported = Some(Unsupported::Truncated);
                    break 'words;
                };
                let len = len as usize;
                let end = at + 7 + len.div_ceil(4);
                if end > words.len() {
                    batch.unsupported = Some(Unsupported::Truncated);
                    break 'words;
                }
                let (x, y, size, anchor) = (number(x), number(y), number(size), number(anchor));
                if finite(&[x, y, size, anchor]) && size > 0.0 && len > 0 {
                    bytes.clear();
                    bytes.extend(
                        words[at + 7..end]
                            .iter()
                            .flat_map(|word| word.to_le_bytes()),
                    );
                    bytes.truncate(len);
                    let whole = String::from_utf8_lossy(&bytes);
                    let size = size * screen.density;
                    written.clear();
                    let missing = parts(&whole).find_map(|part| {
                        let part = write(part, size, c);
                        part.map(|part| written.push(part)).err()
                    });
                    let why = match missing {
                        None => {
                            text(&mut out, [x, y, anchor], &written, c);
                            None
                        }
                        Some(Unwritten::Full) => Some(Unsupported::Texts),
                        Some(Unwritten::Never) => Some(Unsupported::Text),
                    };
                    if why.is_some_and(|why| !batch.refuse(why, refused)) {
                        break 'words;
                    }
                }
                at = end;
            }
            SPRITE => {
                // id, columns, rows, src rect, x, y, w, h, rotation, tint.
                let fields: Option<Vec<u32>> = (0..14).map(|i| word(at + i)).collect();
                let Some(fields) = fields else {
                    batch.unsupported = Some(Unsupported::Truncated);
                    break 'words;
                };
                let id = fields[1];
                let Some(image) = frame.images.get(&id).map(Arc::clone) else {
                    batch.unsupported = Some(Unsupported::ImageMissing);
                    break 'words;
                };
                let (columns, rows) = (image.columns as i32, image.rows() as i32);
                let source = [
                    fields[4] as i32,
                    fields[5] as i32,
                    fields[6] as i32,
                    fields[7] as i32,
                ];
                let place = [
                    number(fields[8]),
                    number(fields[9]),
                    number(fields[10]),
                    number(fields[11]),
                ];
                let rotation = number(fields[12]);
                // What the painter skips, this skips: a word size
                // that is not the image's, a source rect outside
                // it, a width of nothing, a height below nothing.
                if fields[2] != columns as u32
                    || fields[3] != rows as u32
                    || place[2] == 0.0
                    || place[3] < 0.0
                    || !inside(source, columns, rows)
                {
                    at += 14;
                    continue 'words;
                }
                if !finite(&place) || !rotation.is_finite() {
                    at += 14;
                    continue 'words;
                }
                let key = TextureKey::of(id, &image);
                let (cols, rows) = (columns as f32, rows as f32);
                let u0 = source[0] as f32 / cols;
                let u1 = (source[0] + source[2]) as f32 / cols;
                let v0 = source[1] as f32 / rows;
                let v1 = (source[1] + source[3]) as f32 / rows;
                out.sample(key);
                sprite(
                    &mut out,
                    place,
                    [u0, v0, u1, v1],
                    rotation,
                    channels(fields[13]),
                );
                at += 14;
            }
            TREE => {
                batch.unsupported = Some(Unsupported::Tree);
                break 'words;
            }
            other => {
                batch.unsupported = Some(Unsupported::Unknown(other));
                break 'words;
            }
        }
    }
    out.close();
    batch.quads = out.quads;
    batch.runs = out.runs;
    batch
}

/// `decode` with the texts in `letters`. When they have no room there, it
/// starts again with those of this frame alone.
pub fn decode_with<S>(
    letters: &mut Letters,
    pen: Option<&dyn Pen>,
    frame: &Frame<S>,
    screen: Area,
    refused: Refused,
) -> Batch {
    let decoded = |letters: &mut Letters| {
        decode(frame, screen, refused, |text, size, color| {
            letters.write(pen.ok_or(Unwritten::Never)?, text, size, color)
        })
    };
    let batch = decoded(letters);
    let full = Unsupported::Texts;
    if batch.unsupported != Some(full) && !batch.left_out.contains(&full) {
        return batch;
    }
    letters.clear();
    decoded(letters)
}

/// The renderer's texture bookkeeping, pure: which keys are held,
/// what they cost, and which must go before a new one fits. The
/// handles live in `micro-vulkan`, which destroys what this names and
/// inserts only after an upload succeeded, so the two never drift.
/// A frame in flight may still sample what is named here, so the
/// caller waits for the device before it destroys it; it also protects
/// every key the frame about to be drawn samples.
pub struct TextureCache {
    entries: BTreeMap<TextureKey, CacheEntry>,
    /// Of all the entries.
    bytes: usize,
    clock: u64,
}

struct CacheEntry {
    bytes: usize,
    last: u64,
}

impl Default for TextureCache {
    fn default() -> Self {
        Self::new()
    }
}

impl TextureCache {
    pub fn new() -> Self {
        Self {
            entries: BTreeMap::new(),
            bytes: 0,
            clock: 0,
        }
    }

    fn contains(&self, key: TextureKey) -> bool {
        self.entries.contains_key(&key)
    }

    /// Marks `key` as just used. `false` when it is not held.
    pub fn touch(&mut self, key: TextureKey) -> bool {
        self.clock += 1;
        match self.entries.get_mut(&key) {
            Some(entry) => {
                entry.last = self.clock;
                true
            }
            None => false,
        }
    }

    /// Plans an insert of `key` costing `bytes`: the held keys to
    /// evict (least recently used first, never one `protected`
    /// names), or `None` when the texture alone is past the caps
    /// or everything held must stay. Plans nothing: the caller
    /// evicts, uploads, then calls `insert`.
    pub fn plan_insert(
        &self,
        key: TextureKey,
        bytes: usize,
        protected: &BTreeSet<TextureKey>,
    ) -> Option<Vec<TextureKey>> {
        if protected.len() > MAX_TEXTURES {
            return None;
        }
        if bytes == 0 || bytes > MAX_TEXTURE_BYTES {
            return None;
        }
        if self.contains(key) {
            return Some(Vec::new());
        }
        let fits = |count, held| count < MAX_TEXTURES && held + bytes <= MAX_TEXTURE_BYTES;
        let mut evict = Vec::new();
        let mut held_bytes = self.bytes;
        let mut held_count = self.entries.len();
        if fits(held_count, held_bytes) {
            return Some(evict);
        }
        let mut candidates: Vec<_> = self
            .entries
            .iter()
            .filter(|(key, _)| !protected.contains(key))
            .collect();
        candidates.sort_by_key(|(_, entry)| entry.last);
        for (key, entry) in candidates {
            evict.push(*key);
            held_bytes -= entry.bytes;
            held_count -= 1;
            if fits(held_count, held_bytes) {
                return Some(evict);
            }
        }
        None
    }

    pub fn insert(&mut self, key: TextureKey, bytes: usize) {
        self.clock += 1;
        let last = self.clock;
        self.remove(key);
        self.entries.insert(key, CacheEntry { bytes, last });
        self.bytes += bytes;
    }

    pub fn remove(&mut self, key: TextureKey) -> bool {
        let removed = self.entries.remove(&key);
        self.bytes -= removed.as_ref().map_or(0, |entry| entry.bytes);
        removed.is_some()
    }

    pub fn clear(&mut self) {
        *self = Self::new();
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.entries.len()
    }

    #[cfg(test)]
    fn total_bytes(&self) -> usize {
        self.bytes
    }

    /// The bytes an image of a key costs on the GPU.
    pub fn key_bytes(key: TextureKey) -> usize {
        key.bytes()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::Arc;
    use std::sync::atomic::AtomicUsize;

    use super::{
        Area, Batch, DrawRun, MAX_POLYGON_POINTS, MAX_TEXTURES, Part, Quad, Refused, TextureCache,
        TextureKey, Turn, Unsupported, triangulate,
    };
    use crate::frame::{Frame, MAX_WORDS, text};
    use crate::image::Image;
    use crate::letters::{Letters, Measure, Pen, Unwritten, Written};

    const SCREEN: Area = Area {
        dp: [100.0, 100.0],
        density: 2.0,
        turn: Turn::None,
    };
    const RED: u32 = 0xFFFF_0000;

    fn word(x: f32) -> u32 {
        x.to_bits()
    }

    fn decode(frame: &Frame, screen: Area) -> Batch {
        super::decode(frame, screen, Refused::EndsFrame, |_, _, _| {
            Err(Unwritten::Full)
        })
    }

    fn frame(words: Vec<u32>) -> Frame {
        Frame::from(words)
    }

    fn image(columns: usize, pixels: &[u32]) -> Arc<Image> {
        let used = Arc::new(AtomicUsize::new(0));
        let image = Image::from_argb(
            columns as i64,
            (pixels.len() / columns) as i64,
            pixels.to_vec(),
            &used,
        )
        .unwrap();
        Arc::new(image)
    }

    fn key(id: u32, token: u64, columns: u32, rows: u32) -> TextureKey {
        TextureKey {
            id,
            token,
            columns,
            rows,
        }
    }

    fn rect_words(x: f32, y: f32, w: f32, h: f32, r: f32) -> Vec<u32> {
        vec![2, word(x), word(y), word(w), word(h), word(r), RED]
    }

    fn sprite_words(
        id: u32,
        cols: u32,
        rows: u32,
        src: [i32; 4],
        place: [f32; 4],
        rotation: f32,
        tint: u32,
    ) -> Vec<u32> {
        let mut words = vec![7, id, cols, rows];
        words.extend(src.map(|value| value as u32));
        words.extend(place.map(word));
        words.extend([word(rotation), tint]);
        words
    }

    fn frame_with(words: Vec<u32>, images: &[(u32, Arc<Image>)]) -> Frame {
        let mut frame = frame(words);
        frame.images = images.iter().cloned().collect::<BTreeMap<_, _>>();
        frame
    }

    fn runs(batch: &Batch) -> Vec<(u32, u32, Option<TextureKey>)> {
        batch
            .runs
            .iter()
            .map(|run: &DrawRun| (run.first, run.count, run.texture))
            .collect()
    }

    #[test]
    fn a_turned_screen_takes_a_turned_image() {
        // Where the top left and the top right corner of the window
        // fall, clockwise as the transform says.
        let (left, right) = ([-1.0, -1.0], [1.0, -1.0]);
        let rows = [
            (0x1, [2160, 1080], left, right),
            (0x2, [1080, 2160], [1.0, -1.0], [1.0, 1.0]),
            (0x4, [2160, 1080], [1.0, 1.0], [-1.0, 1.0]),
            (0x8, [1080, 2160], [-1.0, 1.0], [-1.0, -1.0]),
        ];
        for (transform, sides, top_left, top_right) in rows {
            let turn = Turn::of(transform);
            assert_eq!(turn.image([2160, 1080]), sides, "{transform:#x}");
            assert_eq!(turn.place(left), top_left, "{transform:#x}");
            assert_eq!(turn.place(right), top_right, "{transform:#x}");
        }
    }

    fn near(corner: [f32; 2], want: [f32; 2]) -> bool {
        (corner[0] - want[0]).abs() < 1e-5 && (corner[1] - want[1]).abs() < 1e-5
    }

    /// A corner in dp.
    fn at(corner: [f32; 2]) -> [f32; 2] {
        corner.map(|clip| (clip + 1.0) * 50.0)
    }

    #[test]
    fn a_plain_rect_fills_its_corners() {
        let words = rect_words(10.0, 20.0, 30.0, 40.0, 0.0);
        let batch = decode(&frame(words), SCREEN);
        assert_eq!(batch.unsupported, None);
        assert_eq!(runs(&batch), vec![(0, 1, None)]);
        let quad = batch.quads[0];
        let want = [[10.0, 20.0], [40.0, 20.0], [40.0, 60.0], [10.0, 60.0]];
        for (corner, want) in quad.corners.into_iter().zip(want) {
            assert!(near(at(corner), want), "{corner:?}");
        }
        assert_eq!(quad.detail, Quad::FLAT);
        assert_eq!(quad.color, [0xFF, 0, 0, 0xFF]);
    }

    /// The box of each one, in dp and with the half pixel of its edge (a
    /// quarter of a dp), and its half sides and radius, in pixels.
    #[test]
    fn round_shapes_are_one_box_with_an_edge() {
        let circle = |r: f32| vec![3, word(50.0), word(50.0), word(r), RED];
        let line = |[x1, y1, x2, y2]: [f32; 4], width: f32| {
            let mut words = vec![4];
            words.extend([x1, y1, x2, y2, width].map(word));
            words.push(RED);
            words
        };
        let rows = [
            (
                "circle",
                circle(10.0),
                [39.75, 39.75],
                [60.25, 60.25],
                [20.0, 20.0, 20.0],
            ),
            (
                "rounded rect",
                rect_words(10.0, 20.0, 40.0, 20.0, 4.0),
                [9.75, 19.75],
                [50.25, 40.25],
                [40.0, 20.0, 8.0],
            ),
            (
                "a radius past half of the short side",
                rect_words(10.0, 20.0, 40.0, 20.0, 500.0),
                [9.75, 19.75],
                [50.25, 40.25],
                [40.0, 20.0, 20.0],
            ),
            (
                "line to the right",
                line([10.0, 50.0, 90.0, 50.0], 10.0),
                [4.75, 44.75],
                [95.25, 55.25],
                [90.0, 10.0, 10.0],
            ),
            (
                "line up: its box is turned",
                line([50.0, 90.0, 50.0, 10.0], 10.0),
                [44.75, 95.25],
                [55.25, 4.75],
                [90.0, 10.0, 10.0],
            ),
            (
                "line of length zero",
                line([50.0, 50.0, 50.0, 50.0], 10.0),
                [44.75, 44.75],
                [55.25, 55.25],
                [10.0, 10.0, 10.0],
            ),
        ];
        for (name, words, first, third, [along, across, radius]) in rows {
            let batch = decode(&frame(words), SCREEN);
            assert_eq!(runs(&batch), vec![(0, 1, None)], "{name}");
            let quad = batch.quads[0];
            assert!(near(at(quad.corners[0]), first), "{name}: {quad:?}");
            assert!(near(at(quad.corners[2]), third), "{name}: {quad:?}");
            assert_eq!(quad.detail, [along, across, radius, -1.0], "{name}");
        }
    }

    #[test]
    fn a_turned_screen_turns_the_quads() {
        let turned = Area {
            turn: Turn::Quarter,
            ..SCREEN
        };
        let words = rect_words(0.0, 0.0, 50.0, 100.0, 0.0);
        let batch = decode(&frame(words), turned);
        // The left half of the window is the top half of the image.
        let want = [[1.0, -1.0], [1.0, 0.0], [-1.0, 0.0], [-1.0, -1.0]];
        assert_eq!(batch.quads[0].corners, want);
    }

    #[test]
    fn dead_rects_and_nonfinite_shapes_draw_nothing() {
        for words in [
            rect_words(10.0, 10.0, -5.0, 10.0, 0.0),
            rect_words(10.0, 10.0, 10.0, 0.0, 0.0),
            rect_words(f32::NAN, 10.0, 10.0, 10.0, 0.0),
            rect_words(3e38, 10.0, 3e38, 10.0, 0.0),
            rect_words(10.0, 10.0, 3e38, 3e38, 5.0),
            vec![3, word(50.0), word(50.0), word(3e38), RED],
            vec![3, word(50.0), word(50.0), word(-2.0), RED],
        ] {
            let batch = decode(&frame(words), SCREEN);
            assert_eq!(batch.unsupported, None);
            assert!(batch.quads.is_empty());
            assert!(batch.runs.is_empty());
        }
    }

    #[test]
    fn what_a_large_shape_covers_whole_is_drawn_apart() {
        let screen = Area {
            dp: [500.0, 500.0],
            ..SCREEN
        };
        let small = rect_words(0.0, 0.0, 10.0, 10.0, 0.0);
        let large = |radius| rect_words(0.0, 0.0, 120.0, 100.0, radius);
        let triangle = polygon_words(&[[0.0, 0.0], [200.0, 0.0], [0.0, 200.0]]);
        let split = vec![Part::Middle, Part::Rim];
        let rows = [
            (small.clone(), vec![]),
            (rect_words(0.0, 0.0, 100.0, 90.0, 0.0), vec![]),
            (rect_words(0.0, 0.0, 110.0, 100.0, 20.0), vec![]),
            (large(0.0), vec![Part::Plain]),
            (large(10.0), split.clone()),
            (
                vec![3, word(200.0), word(200.0), word(100.0), RED],
                split.clone(),
            ),
            (triangle, vec![Part::Plain]),
            (rect_words(500.0, 0.0, 120.0, 100.0, 10.0), vec![]),
            (rect_words(-100.0, 0.0, 120.0, 100.0, 0.0), vec![]),
            (rect_words(-100.0, 0.0, 320.0, 100.0, 10.0), split.clone()),
        ];
        for (shape, parts) in rows {
            let words = [small.clone(), shape, small.clone()].concat();
            let batch = decode(&frame(words), screen);
            assert_eq!(batch.quads.len(), 3);
            let runs: Vec<_> = batch
                .runs
                .iter()
                .map(|r| (r.first, r.count, r.part))
                .collect();
            let mut want = vec![(0, 1, Part::Whole)];
            want.extend(parts.iter().map(|part| (1, 1, *part)));
            want.push((2, 1, Part::Whole));
            if parts.is_empty() {
                want = vec![(0, 3, Part::Whole)];
            }
            assert_eq!(runs, want);
        }
    }

    #[test]
    fn a_large_shape_leaves_the_sprites_around_it_their_image() {
        let screen = Area {
            dp: [500.0, 500.0],
            ..SCREEN
        };
        let image = image(4, &[0xFFFF_FFFF; 8]);
        let place = [10.0, 10.0, 20.0, 20.0];
        let sprite = sprite_words(7, 4, 2, [0, 0, 4, 2], place, 0.0, RED);
        let large = rect_words(0.0, 0.0, 120.0, 100.0, 10.0);
        let words = [sprite.clone(), large, sprite].concat();
        let own = Some(TextureKey::of(7, &image));
        let run = |first, texture, part| DrawRun {
            first,
            count: 1,
            texture,
            part,
        };
        let batch = decode(&frame_with(words, &[(7, image)]), screen);
        let want = [
            run(0, own, Part::Whole),
            run(1, None, Part::Middle),
            run(1, None, Part::Rim),
            run(2, own, Part::Whole),
        ];
        assert_eq!(batch.runs, want);
    }

    #[test]
    fn a_clear_restarts_the_frame() {
        let mut words = rect_words(0.0, 0.0, 10.0, 10.0, 0.0);
        words.extend([1, 0xFF00_00FF]);
        words.extend([3, word(50.0), word(50.0), word(25.0), RED]);
        let batch = decode(&frame(words), SCREEN);
        assert_eq!(batch.clear, [0.0, 0.0, 1.0, 1.0]);
        assert_eq!(runs(&batch), vec![(0, 1, None)]);
        assert_eq!(batch.quads.len(), 1);
    }

    #[test]
    fn polygons_triangulate_concave_shapes_and_reject_crossed_ones() {
        let poly = |points: &[f32]| {
            let mut words = vec![5, RED, points.len() as u32];
            words.extend(points.iter().map(|value| word(*value)));
            decode(&frame(words), SCREEN)
        };
        // One triangle.
        let batch = poly(&[10.0, 10.0, 90.0, 10.0, 10.0, 90.0]);
        assert_eq!(batch.quads.len(), 1);
        // A concave chevron: 5 points -> 3 triangles, none lost.
        let chevron = [10.0, 10.0, 90.0, 10.0, 50.0, 50.0, 90.0, 90.0, 10.0, 90.0];
        let batch = poly(&chevron);
        assert_eq!(batch.unsupported, None);
        assert_eq!(batch.quads.len(), 3);
        // The triangles' dp area is the polygon's (shoelace).
        let area = |points: &[[f32; 2]]| {
            let mut sum = 0.0;
            for pair in points.windows(2) {
                sum += pair[0][0] * pair[1][1] - pair[1][0] * pair[0][1];
            }
            sum.abs() / 2.0
        };
        let mut total = 0.0;
        for quad in &batch.quads {
            let [a, b, c, last] = quad.corners.map(at);
            assert_eq!(c, last);
            total += area(&[a, b, c, a]);
        }
        let mut outline: Vec<[f32; 2]> = chevron
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| [pair[0], pair[1]])
            .collect();
        outline.push(outline[0]);
        assert!(
            (total - area(&outline)).abs() < 1e-3,
            "{total} vs {}",
            area(&outline)
        );
        // Collinear points go away without a fight; a bowtie crosses
        // itself and is Java's frame, whole.
        assert_eq!(
            triangulate(&[
                [0.0, 0.0],
                [5.0, 0.0],
                [10.0, 0.0],
                [10.0, 10.0],
                [0.0, 10.0]
            ])
            .map(|t| t.len()),
            Some(2)
        );
        let crossed = poly(&[10.0, 10.0, 90.0, 90.0, 90.0, 10.0, 10.0, 90.0]);
        assert_eq!(crossed.unsupported, Some(Unsupported::Polygon));
        assert_eq!(poly(&[0.0, 0.0, 5.0, 0.0, 10.0, 0.0]).quads.len(), 0);
    }

    fn convex_points(count: usize) -> Vec<[f32; 2]> {
        (0..count)
            .map(|i| {
                let angle =
                    -std::f64::consts::FRAC_PI_2 + std::f64::consts::TAU * i as f64 / count as f64;
                [
                    (50.0 + 40.0 * angle.cos()) as f32,
                    (50.0 + 40.0 * angle.sin()) as f32,
                ]
            })
            .collect()
    }

    fn polygon_words(points: &[[f32; 2]]) -> Vec<u32> {
        let mut words = vec![5, RED, (2 * points.len()) as u32];
        for point in points {
            words.extend([word(point[0]), word(point[1])]);
        }
        words
    }

    #[test]
    fn a_polygon_past_the_point_cap_is_javas_at_once() {
        let points = convex_points(10_000);
        assert_eq!(triangulate(&points), None);
        let batch = decode(&frame(polygon_words(&points)), SCREEN);
        assert_eq!(batch.unsupported, Some(Unsupported::Polygon));
        assert!(batch.quads.is_empty());
    }

    #[test]
    fn a_polygon_at_the_point_cap_triangulates_fully() {
        let points = convex_points(MAX_POLYGON_POINTS);
        let batch = decode(&frame(polygon_words(&points)), SCREEN);
        assert_eq!(batch.unsupported, None);
        assert_eq!(
            batch.quads.len(),
            MAX_POLYGON_POINTS - 2,
            "every ear but the last triangle"
        );
    }

    #[test]
    fn a_pentagram_crosses_itself_so_it_is_javas() {
        let ring = convex_points(5);
        let star: Vec<[f32; 2]> = [0, 2, 4, 1, 3].map(|i| ring[i]).to_vec();
        let batch = decode(&frame(polygon_words(&star)), SCREEN);
        assert_eq!(batch.unsupported, Some(Unsupported::Polygon));
    }

    #[test]
    fn a_refused_shape_may_be_left_out_alone() {
        let ring = convex_points(5);
        let star: Vec<[f32; 2]> = [0, 2, 4, 1, 3].map(|i| ring[i]).to_vec();
        let mut words = rect_words(10.0, 10.0, 20.0, 20.0, 0.0);
        words.extend(polygon_words(&star));
        words.extend(polygon_words(&star));
        words.extend([1, 0x80FF_0000]);
        crate::frame::text(&mut words, [0.0, 9.0, 9.0, 0.0], 0, "x");
        words.extend(rect_words(10.0, 10.0, 20.0, 20.0, 0.0));
        let batch = super::decode(&frame(words), SCREEN, Refused::IsLeftOut, |_, _, _| {
            Err(Unwritten::Never)
        });
        assert_eq!(batch.unsupported, None);
        assert_eq!(batch.left_out, [Unsupported::Polygon, Unsupported::Text]);
        // The clear covers the first rect, over the black of the start.
        let colors: Vec<_> = batch.quads.iter().map(|quad| quad.color[3]).collect();
        assert_eq!(colors, [0xFF, 0x80, 0xFF]);
        assert_eq!(batch.quads[1].corners[0], [-1.0, -1.0]);
        assert_eq!(batch.clear, [0.0, 0.0, 0.0, 1.0]);
    }

    /// Writes each text as a box of its size, twice as wide.
    struct Boxes;

    impl Pen for Boxes {
        fn measure(&self, _: &str, size: f32, _: u32) -> Option<Measure> {
            Some(Measure {
                width: size as usize * 2,
                height: size as usize,
                ..Measure::default()
            })
        }

        fn pixels(&self, out: &mut [u32]) -> bool {
            out.fill(0xFFFF_FFFF);
            true
        }
    }

    /// Sizes of texts are in points of 2 pixels, for an image of 2,048 by 1,024.
    #[test]
    fn a_text_with_no_room_is_left_out_after_a_new_start() {
        let shown = |letters: &mut Letters, sizes: &[f64], refused| {
            let mut words = vec![1, RED];
            for (at, size) in sizes.iter().enumerate() {
                text(&mut words, [0.0, 0.0, *size, 0.0], RED, &"x".repeat(at + 1));
            }
            words.extend(rect_words(10.0, 10.0, 20.0, 20.0, 0.0));
            let batch = super::decode_with(letters, Some(&Boxes), &frame(words), SCREEN, refused);
            (batch.quads.len(), batch.unsupported, batch.left_out)
        };
        let (full, never) = (Unsupported::Texts, Unsupported::Text);
        let rows = [
            // The image is full of the frame before.
            (&[300.0][..], Refused::IsLeftOut, (2, None, vec![])),
            (&[300.0][..], Refused::EndsFrame, (2, None, vec![])),
            // Only one of the two has room, and the small one after them.
            (
                &[300.0, 300.0, 50.0][..],
                Refused::IsLeftOut,
                (3, None, vec![full]),
            ),
            (
                &[300.0, 300.0][..],
                Refused::EndsFrame,
                (1, Some(full), vec![]),
            ),
            (
                &[600.0, 50.0][..],
                Refused::IsLeftOut,
                (2, None, vec![never]),
            ),
            (
                &[600.0, 50.0][..],
                Refused::EndsFrame,
                (0, Some(never), vec![]),
            ),
        ];
        for (sizes, refused, expected) in rows {
            let mut letters = Letters::default();
            let before = shown(&mut letters, &[400.0], refused);
            assert_eq!(before, (2, None, vec![]));
            let found = shown(&mut letters, sizes, refused);
            assert_eq!(found, expected, "{sizes:?} {refused:?}");
        }
        let words = {
            let mut words = rect_words(10.0, 10.0, 20.0, 20.0, 0.0);
            text(&mut words, [0.0, 0.0, 9.0, 0.0], RED, "x");
            words
        };
        let mut letters = Letters::default();
        let none = super::decode_with(
            &mut letters,
            None,
            &frame(words),
            SCREEN,
            Refused::IsLeftOut,
        );
        assert_eq!((none.quads.len(), none.left_out), (1, vec![never]));
    }

    #[test]
    fn any_translucent_clear_is_javas_an_opaque_one_anywhere_is_not() {
        // After shapes, and opening the frame alike: Java blends
        // a translucent clear over what is on the screen (the
        // previous frame for an opening one), a render-pass
        // clear replaces it.
        let mut words = rect_words(10.0, 10.0, 20.0, 20.0, 0.0);
        words.extend([1, 0x80FF_0000]);
        let batch = decode(&frame(words), SCREEN);
        assert_eq!(batch.unsupported, Some(Unsupported::TranslucentClear));
        let mut words = vec![1, 0x80FF_0000];
        words.extend(rect_words(10.0, 10.0, 20.0, 20.0, 0.0));
        let batch = decode(&frame(words), SCREEN);
        assert_eq!(batch.unsupported, Some(Unsupported::TranslucentClear));
        // An opaque clear mid-frame still restarts the frame.
        let mut words = rect_words(10.0, 10.0, 20.0, 20.0, 0.0);
        words.extend([1, 0xFF00_00FF]);
        let batch = decode(&frame(words), SCREEN);
        assert_eq!(batch.unsupported, None);
        assert!(batch.quads.is_empty());
        assert_eq!(batch.clear, [0.0, 0.0, 1.0, 1.0]);
    }

    #[test]
    fn texture_keys_stop_one_past_the_cache_cap() {
        let runs: Vec<DrawRun> = (0..MAX_TEXTURES as u32 + 6)
            .map(|i| DrawRun {
                first: 0,
                count: 6,
                texture: Some(key(i, i as u64, 10, 10)),
                part: Part::Whole,
            })
            .collect();
        let batch = Batch {
            runs,
            ..Batch::default()
        };
        assert_eq!(batch.texture_keys().len(), MAX_TEXTURES + 1);
    }

    #[test]
    fn a_crossed_polygon_past_the_cross_check_still_clips() {
        // 600 points: past CROSS_CHECK_MAX the crossing check is
        // skipped (documented divergence), so this one's single
        // crossing (chords 0-2 and 1-3) reaches the ear clip,
        // which triangulates it anyway — the fill can differ
        // from Java's, pinned here so the limit is a choice
        // on record, not a surprise.
        let ring = convex_points(600);
        let mut points = vec![ring[0], ring[2], ring[1]];
        points.extend_from_slice(&ring[3..]);
        assert_eq!(triangulate(&points).map(|t| t.len()), Some(598));
    }

    #[test]
    fn a_triangle_huge_enough_to_overflow_a_cross_is_javas() {
        let huge = 3e38f32;
        let points = [[0.0, 0.0], [huge, 0.0], [0.0, huge]];
        assert_eq!(triangulate(&points), None);
        let batch = decode(&frame(polygon_words(&points)), SCREEN);
        assert_eq!(batch.unsupported, Some(Unsupported::Polygon));
    }

    #[test]
    fn a_sprite_turned_and_mirrored_at_once() {
        let image = image(4, &[0xFFFF_FFFF; 8]);
        // Negative width mirrors, over x 30 to 50; a quarter turn then
        // rotates the quad about its centre (40, 20): its corner (50, 10),
        // with the uv (0, 0), lands at (50, 30).
        let words = sprite_words(
            7,
            4,
            2,
            [0, 0, 4, 2],
            [30.0, 10.0, -20.0, 20.0],
            90.0,
            0xFFFF_FFFF,
        );
        let batch = decode(&frame_with(words, &[(7, image)]), SCREEN);
        assert_eq!(batch.unsupported, None);
        let quad = batch.quads[0];
        assert!(near(at(quad.corners[0]), [50.0, 30.0]), "{quad:?}");
        assert!(near(at(quad.corners[1]), [50.0, 10.0]), "{quad:?}");
        assert_eq!(quad.detail, [0.0, 0.0, 1.0, 1.0]);
    }

    #[test]
    fn a_sprite_with_a_negative_height_or_nan_turn_draws_nothing() {
        let image = image(4, &[0xFFFF_FFFF; 8]);
        for words in [
            sprite_words(
                7,
                4,
                2,
                [0, 0, 4, 2],
                [10.0, 10.0, 20.0, -5.0],
                0.0,
                0xFFFF_FFFF,
            ),
            sprite_words(
                7,
                4,
                2,
                [0, 0, 4, 2],
                [10.0, 10.0, 20.0, 20.0],
                f32::NAN,
                0xFFFF_FFFF,
            ),
        ] {
            let batch = decode(&frame_with(words, &[(7, image.clone())]), SCREEN);
            assert_eq!(batch.unsupported, None);
            assert!(batch.quads.is_empty());
        }
    }

    #[test]
    fn the_digits_of_a_text_are_apart() {
        let rows = [
            ("wave", vec!["wave"]),
            ("x 105, y", vec!["x ", "1", "0", "5", ", y"]),
            ("7", vec!["7"]),
            ("\u{E1}9", vec!["\u{E1}", "9"]),
            ("1\u{20E3} 25", vec!["1\u{20E3} 25"]),
            ("", vec![]),
        ];
        for (text, want) in rows {
            assert_eq!(super::parts(text).collect::<Vec<_>>(), want);
        }
        // Each one starts where the last one ends, at the nearest pixel.
        let mut words = Vec::new();
        text(&mut words, [50.0, 50.0, 8.0, 1.0], RED, "105");
        let batch = super::decode(&frame(words), SCREEN, Refused::EndsFrame, |_, _, _| {
            Ok(Written {
                at: [0, 0],
                measure: Measure {
                    width: 8,
                    height: 12,
                    advance: 9.4,
                    ..Measure::default()
                },
                colored: false,
            })
        });
        let starts: Vec<_> = batch.quads.iter().map(|q| at(q.corners[0])[0]).collect();
        // From 71.8 on: 72, 81 and 91 of the pixels, two in a dp.
        assert_eq!(starts.len(), 3);
        for (start, want) in starts.iter().zip([36.0, 40.5, 45.5]) {
            assert!((start - want).abs() < 0.01, "{starts:?}");
        }
    }

    #[test]
    fn a_text_is_drawn_in_its_turn_from_a_whole_pixel() {
        let text = |x, y, anchor, color| {
            let mut words = Vec::new();
            text(&mut words, [x, y, 8.0, anchor], color, "hi");
            words
        };
        let written = Written {
            at: [512, 256],
            measure: Measure {
                left: 1,
                top: -10,
                width: 20,
                height: 12,
                advance: 24.0,
            },
            colored: false,
        };
        let mut words = rect_words(0.0, 0.0, 10.0, 10.0, 0.0);
        words.extend(text(50.1, 50.0, 0.5, 0x80FF_0000));
        words.extend(rect_words(0.0, 0.0, 10.0, 10.0, 0.0));
        let batch = super::decode(
            &frame(words),
            SCREEN,
            Refused::EndsFrame,
            |text, size, _| {
                assert_eq!((text, size), ("hi", 16.0));
                Ok(written)
            },
        );
        assert_eq!(runs(&batch), vec![(0, 3, Some(TextureKey::LETTERS))]);
        assert!(batch.texture_keys().is_empty());
        let quad = batch.quads[1];
        // 100.2 - 12 is pixel 88, and there are two in a dp.
        assert!(near(at(quad.corners[0]), [44.5, 45.0]), "{quad:?}");
        assert!(near(at(quad.corners[2]), [54.5, 51.0]), "{quad:?}");
        assert_eq!(quad.detail, [0.25, 0.25, 532.0 / 2048.0, 268.0 / 1024.0]);
        assert_eq!(quad.color, [0xFF, 0, 0, 0x80]);
        // An emoji keeps its colors, and one with no room is Java's frame.
        let words = text(50.0, 50.0, 0.0, 0x80FF_0000);
        let colored = Written {
            colored: true,
            ..written
        };
        let batch = super::decode(
            &frame(words.clone()),
            SCREEN,
            Refused::EndsFrame,
            |_, _, _| Ok(colored),
        );
        assert_eq!(batch.quads[0].color, [0xFF, 0xFF, 0xFF, 0x80]);
        let batch = decode(&frame(words), SCREEN);
        assert_eq!(batch.unsupported, Some(Unsupported::Texts));
        let words = text(50.0, 50.0, 0.0, 0x80FF_0000);
        let batch = super::decode(&frame(words), SCREEN, Refused::EndsFrame, |_, _, _| {
            Err(Unwritten::Never)
        });
        assert_eq!(batch.unsupported, Some(Unsupported::Text));
    }

    #[test]
    fn a_sprite_key_uvs_and_quarter_turn() {
        let image = image(4, &[0xFFFF_FFFF; 8]);
        let words = sprite_words(7, 4, 2, [1, 0, 2, 2], [10.0, 10.0, 20.0, 20.0], 90.0, RED);
        let want = TextureKey::of(7, &image);
        let batch = decode(&frame_with(words, &[(7, image)]), SCREEN);
        assert_eq!(batch.unsupported, None, "{batch:?}");
        assert_eq!(runs(&batch), vec![(0, 1, Some(want))]);
        let quad = batch.quads[0];
        // Source rect (1,0,2,2) of a 4x2 image: u 0.25..0.75, v 0..1.
        assert_eq!(quad.detail, [0.25, 0.0, 0.75, 1.0]);
        assert_eq!(quad.color, [0xFF, 0, 0, 0xFF]);
        // A quarter turn clockwise about (20,20) dp sends the rect's
        // top-left (10,10) to its top-right (30,10).
        assert!(near(at(quad.corners[0]), [30.0, 10.0]), "{quad:?}");
    }

    #[test]
    fn sprites_mirror_skip_and_batch_by_texture() {
        let image = image(4, &[0xFFFF_FFFF; 8]);
        let token = image.token();
        let mut words = sprite_words(
            7,
            4,
            2,
            [0, 0, 4, 2],
            [30.0, 10.0, -20.0, 20.0],
            0.0,
            0xFFFF_FFFF,
        );
        // A second sprite on the same image continues the same run.
        words.extend(sprite_words(
            7,
            4,
            2,
            [2, 0, 2, 2],
            [60.0, 10.0, 20.0, 20.0],
            0.0,
            0xFFFF_FFFF,
        ));
        let batch = decode(&frame_with(words, &[(7, image.clone())]), SCREEN);
        assert_eq!(batch.unsupported, None);
        let want = key(7, token, 4, 2);
        assert_eq!(runs(&batch), vec![(0, 2, Some(want))]);
        // Negative width mirrors, over `x` to `x - w`: the first corner, with
        // the left of the image, is the right one.
        let quad = batch.quads[0];
        assert!(near(at(quad.corners[0]), [50.0, 10.0]), "{quad:?}");
        assert!(near(at(quad.corners[1]), [30.0, 10.0]), "{quad:?}");
        assert_eq!(quad.detail, [0.0, 0.0, 1.0, 1.0]);
    }

    #[test]
    fn only_another_image_cuts_a_run() {
        let images = [
            (7, image(4, &[0xFFFF_FFFF; 8])),
            (8, image(4, &[0xFFFF_FFFF; 8])),
        ];
        let [first, second] = [0, 1].map(|i| Some(TextureKey::of(images[i].0, &images[i].1)));
        let mut words = Vec::new();
        // `None` is a shape.
        for id in [None, Some(7), None, Some(7), Some(8), None, Some(7)] {
            words.extend(match id {
                None => rect_words(0.0, 0.0, 10.0, 10.0, 2.0),
                Some(id) => {
                    let place = [10.0, 10.0, 20.0, 20.0];
                    sprite_words(id, 4, 2, [0, 0, 4, 2], place, 0.0, RED)
                }
            });
        }
        let batch = decode(&frame_with(words, &images), SCREEN);
        assert_eq!(
            runs(&batch),
            vec![(0, 4, first), (4, 2, second), (6, 1, first)]
        );
    }

    #[test]
    fn two_images_same_id_and_sides_never_share_a_key() {
        let a = image(4, &[0xFFFF_FFFF; 8]);
        let b = image(4, &[0xFFFF_FFFF; 8]);
        assert_ne!(a.token(), 0);
        assert_ne!(a.token(), b.token());
        assert_ne!(TextureKey::of(7, &a), TextureKey::of(7, &b));
        // The same image, asked twice, is the same key.
        assert_eq!(TextureKey::of(7, &a), TextureKey::of(7, &a));
        assert_eq!(TextureKey::of(7, &b), TextureKey::of(7, &b));
    }

    #[test]
    fn a_sprite_outside_its_image_is_skipped_a_missing_one_is_java_s() {
        let image = image(4, &[0xFFFF_FFFF; 8]);
        let words = sprite_words(
            7,
            4,
            2,
            [3, 0, 2, 2],
            [10.0, 10.0, 20.0, 20.0],
            0.0,
            0xFFFF_FFFF,
        );
        let batch = decode(&frame_with(words, &[(7, image.clone())]), SCREEN);
        assert_eq!(batch.unsupported, None);
        assert!(batch.quads.is_empty());
        let words = sprite_words(
            9,
            4,
            2,
            [0, 0, 4, 2],
            [10.0, 10.0, 20.0, 20.0],
            0.0,
            0xFFFF_FFFF,
        );
        let batch = decode(&frame_with(words, &[(7, image)]), SCREEN);
        assert_eq!(batch.unsupported, Some(Unsupported::ImageMissing));
    }

    #[test]
    fn unsupported_words_and_truncation_are_named() {
        assert_eq!(
            decode(&frame(vec![8, 0]), SCREEN).unsupported,
            Some(Unsupported::Tree)
        );
        assert_eq!(
            decode(&frame(vec![99]), SCREEN).unsupported,
            Some(Unsupported::Unknown(99))
        );
        assert_eq!(
            decode(&frame(vec![2, word(1.0)]), SCREEN).unsupported,
            Some(Unsupported::Truncated)
        );
        assert_eq!(
            decode(
                &frame(rect_words(0.0, 0.0, 1.0, 1.0, 0.0)),
                Area {
                    dp: [0.0, 10.0],
                    ..SCREEN
                }
            )
            .unsupported,
            Some(Unsupported::Truncated)
        );
    }

    #[test]
    fn a_frame_of_all_its_words_is_drawn() {
        let mut words = Vec::new();
        while words.len() + 5 <= MAX_WORDS {
            words.extend([3, word(50.0), word(50.0), word(25.0), RED]);
        }
        let batch = decode(&frame(words), SCREEN);
        assert_eq!(batch.unsupported, None);
        assert_eq!(runs(&batch), vec![(0, 52_428, None)]);
    }

    #[test]
    fn the_cache_evicts_lru_never_protected_and_stays_bounded() {
        let mut cache = TextureCache::new();
        let keys: Vec<_> = (0..MAX_TEXTURES as u32)
            .map(|id| key(id, id as u64, 10, 10))
            .collect();
        for (id, entry) in keys.iter().enumerate() {
            assert!(
                cache
                    .plan_insert(*entry, 400, &BTreeSet::new())
                    .unwrap()
                    .is_empty()
            );
            cache.insert(*entry, 400);
            assert_eq!(cache.len(), id + 1);
        }
        // Touch the oldest: the next insert must take the new oldest.
        assert!(cache.touch(keys[0]));
        let extra = key(5099, 5099, 10, 10);
        let evict = cache
            .plan_insert(extra, 400, &BTreeSet::from([keys[1]]))
            .unwrap();
        assert_eq!(evict, vec![keys[2]]);
        for evicted in &evict {
            assert!(cache.remove(*evicted));
        }
        cache.insert(extra, 400);
        assert_eq!(cache.len(), MAX_TEXTURES);
        // Protecting everything held refuses the insert outright.
        let held: BTreeSet<_> = (0..MAX_TEXTURES as u32)
            .map(|id| key(id, id as u64, 10, 10))
            .filter(|entry| cache.contains(*entry))
            .chain([extra])
            .collect();
        assert_eq!(cache.plan_insert(key(5100, 5100, 10, 10), 400, &held), None);
        // One texture past the byte cap is refused before it is held.
        assert_eq!(
            cache.plan_insert(
                key(5101, 5101, 10, 10),
                super::MAX_TEXTURE_BYTES + 4,
                &BTreeSet::new()
            ),
            None
        );
        assert_eq!(
            cache.plan_insert(key(5102, 5102, 10, 10), 0, &BTreeSet::new()),
            None
        );
        cache.clear();
        assert_eq!(cache.len(), 0);
        assert_eq!(cache.total_bytes(), 0);
    }

    #[test]
    fn a_protected_set_past_the_cap_refuses_any_insert() {
        let mut cache = TextureCache::new();
        cache.insert(key(0, 0, 10, 10), 400);
        let protected: BTreeSet<_> = (0..=MAX_TEXTURES as u32)
            .map(|id| key(id, id as u64, 10, 10))
            .collect();
        assert_eq!(protected.len(), MAX_TEXTURES + 1);
        assert_eq!(
            cache.plan_insert(key(99, 99, 10, 10), 400, &protected),
            None
        );
        // Nothing was planned away: the held entry stays.
        assert!(cache.contains(key(0, 0, 10, 10)));
    }

    #[test]
    fn the_cache_evicts_for_bytes_not_only_for_count() {
        let mut cache = TextureCache::new();
        let big = key(1, 1, 100, 100);
        let half = super::MAX_TEXTURE_BYTES / 2;
        cache.insert(big, half);
        cache.insert(key(2, 2, 100, 100), half);
        let evict = cache
            .plan_insert(key(3, 3, 100, 100), half, &BTreeSet::new())
            .unwrap();
        assert_eq!(evict, vec![big]);
        assert_eq!(TextureCache::key_bytes(key(3, 4, 5, 6)), 4 * 5 * 6);
    }
}
