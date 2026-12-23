//! The pure half of the Vulkan Canvas backend: a frame's words
//! (`canvas.rs`, read as `Frame.java` reads them) become one batch of
//! triangles, grouped into runs by the texture they sample. There is
//! no Vulkan and no `unsafe` here, so every shape — and the texture
//! cache's bookkeeping — is tested on the host. `vulkan.rs` uploads
//! and draws what this builds, and anything this refuses
//! (`Batch::unsupported`) is left for the Java painter untouched.
//!
//! The vertex is one shape for geometry and for sprites: geometry
//! carries uv (0, 0) and samples the renderer's 1x1 white texture,
//! so its color comes through alone; a sprite carries its tint as
//! the color and its atlas rect as the uv. Index arithmetic here
//! assumes a 64-bit `usize`: the justfile builds arm64 and x86_64 only.

use std::sync::Arc;

use crate::image::Image;
use crate::surface::Frame;

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) const SEGMENTS: usize = 24;

/// Segments one rounded corner takes.
const CORNER_SEGMENTS: usize = 6;

/// The most vertices one frame may take. Past it the frame is not
/// drawn partly: it falls back to the Java painter whole.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) const MAX_VERTICES: usize = 65_536;

/// The most points one polygon may take to the ear clip. The clip
/// scans the remaining points for every candidate ear, so its
/// work grows with the cube of the point count: past this bound
/// the frame is the Java painter's, whole and at once, instead
/// of a render thread kept busy triangulating. The clip also
/// carries a work budget (see `triangulate`), so no legal-sized
/// polygon can wedge it either.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) const MAX_POLYGON_POINTS: usize = 2048;

/// Polygons up to this many points also get an O(n²)
/// segment-crossing check before the clip. Past it the check is
/// skipped to bound the work, and a crossed polygon may fill
/// differently here than in Java (see `targets.md`).
const CROSS_CHECK_MAX: usize = 512;

/// How many textures the GPU cache holds at most, and their bytes.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) const MAX_TEXTURES: usize = 24;
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) const MAX_TEXTURE_BYTES: usize = 24 * 1024 * 1024;

/// Bytes of HUD text the Java overlay buffer holds (the same count
/// `MainActivity` allocates and `vulkan.rs` re-exports). A frame
/// whose captured text lines would pass it is refused whole.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) const HUD_BYTES: usize = 2048;

/// The most texts one frame may carry to the HUD overlay.
const MAX_TEXTS: usize = 8;

const CLEAR: u32 = 1;
const RECT: u32 = 2;
const CIRCLE: u32 = 3;
const LINE: u32 = 4;
const POLYGON: u32 = 5;
const TEXT: u32 = 6;
const SPRITE: u32 = 7;

/// How far the screen is turned from the panel. A swapchain made for a
/// turn holds images with the sides of the panel, drawn turned: Android
/// shows them as they are, and stretches one of any other size.
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) enum Turn {
    None,
    Quarter,
    Half,
    ThreeQuarters,
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
impl Turn {
    /// Reads a `VkSurfaceTransformFlagBitsKHR`. The mirrored ones, not
    /// expected from a phone, are not supported: their frames look wrong.
    pub(crate) fn of(transform: u32) -> Self {
        match transform {
            0x2 => Self::Quarter,
            0x4 => Self::Half,
            0x8 => Self::ThreeQuarters,
            _ => Self::None,
        }
    }

    /// The sides of the image that holds a window of these sides.
    pub(crate) fn image(self, [width, height]: [u32; 2]) -> [u32; 2] {
        match self {
            Self::None | Self::Half => [width, height],
            Self::Quarter | Self::ThreeQuarters => [height, width],
        }
    }

    /// Where a clip position of the window falls in that image.
    pub(crate) fn place(self, [x, y]: [f32; 2]) -> [f32; 2] {
        match self {
            Self::None => [x, y],
            Self::Quarter => [-y, x],
            Self::Half => [-x, -y],
            Self::ThreeQuarters => [y, -x],
        }
    }
}

/// One vertex: a clip position, then the color as `0xAARRGGBB`
/// floats, then the texture uv.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub struct Vertex {
    pub position: [f32; 2],
    pub color: [f32; 4],
    pub uv: [f32; 2],
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
impl Vertex {
    pub(crate) const SIZE: usize = std::mem::size_of::<Self>();
}

const _: () = {
    assert!(std::mem::size_of::<Vertex>() == 32);
    assert!(std::mem::offset_of!(Vertex, color) == 8);
    assert!(std::mem::offset_of!(Vertex, uv) == 24);
};

/// One `Canvas.text` of a frame, in dp, for the Java HUD overlay:
/// no glyphs are drawn on the GPU path, so a frame's texts travel
/// this way instead (the spike's path, kept).
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub struct HudText {
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub anchor: f32,
    pub color: u32,
    pub text: String,
}

/// Which image a sprite samples: the id the program holds it by,
/// the token minted when that `Image` was built (monotonic and
/// never reused, so an id reused by a later run — or a new image
/// at a freed image's address — can never hit an earlier run's
/// texture), and the image's sides. The renderer's cache is
/// keyed by this.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub struct TextureKey {
    pub id: u32,
    pub token: u64,
    pub columns: u32,
    pub rows: u32,
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
impl TextureKey {
    fn of(id: u32, image: &Image) -> Self {
        Self {
            id,
            token: image.token(),
            columns: image.columns as u32,
            rows: image.rows() as u32,
        }
    }

    /// The cache key of the 1x1 white texture geometry samples.
    pub(crate) const WHITE: Self = Self {
        id: u32::MAX,
        token: 0,
        columns: 1,
        rows: 1,
    };

    fn bytes(self) -> usize {
        (self.columns as usize)
            .saturating_mul(self.rows as usize)
            .saturating_mul(4)
    }
}

/// What made a frame not this backend's to draw. The renderer
/// leaves such a frame in the surface for the Java painter and
/// turns the GPU path off; it never takes the frame first.
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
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
    /// The frame would take more than `MAX_VERTICES` vertices.
    TooManyVertices,
    /// A sprite names an image the frame does not hold.
    ImageMissing,
    /// Any clear whose alpha is not `0xFF`. The Java painter
    /// blends a translucent clear over what is already on the
    /// screen (the previous frame, for an opening clear); a
    /// render pass clear replaces it, so such a frame is the
    /// Java painter's whole. Opaque clears draw here.
    TranslucentClear,
    /// More than `MAX_TEXTS` texts in one frame, or captured
    /// text lines past the `HUD_BYTES` overlay budget. The
    /// overlay path would silently drop the excess; refusing
    /// keeps the frame whole in Java instead.
    TooManyTexts,
}

/// A run of vertices sampling one texture (`None`: the white one).
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub struct DrawRun {
    pub first: u32,
    pub count: u32,
    pub texture: Option<TextureKey>,
}

/// What one frame decodes to, in dp mapped to clip space.
#[derive(Debug, Default, PartialEq)]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub struct Batch {
    pub clear: [f32; 4],
    pub vertices: Vec<Vertex>,
    pub runs: Vec<DrawRun>,
    pub texts: Vec<HudText>,
    pub unsupported: Option<Unsupported>,
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
impl Batch {
    /// The textures the runs sample, each once, in first use order.
    /// Stops as soon as the count passes `MAX_TEXTURES`: the caller
    /// refuses such a frame before evicting anything, so counting
    /// further would only lengthen the list it then throws away.
    pub(crate) fn texture_keys(&self) -> Vec<TextureKey> {
        let mut keys = Vec::new();
        for run in &self.runs {
            if let Some(key) = run.texture
                && !keys.contains(&key)
            {
                keys.push(key);
                if keys.len() > MAX_TEXTURES {
                    break;
                }
            }
        }
        keys
    }
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn color(word: u32) -> [f32; 4] {
    let channel = |shift: u32| ((word >> shift) & 0xff) as f32 / 255.0;
    [channel(16), channel(8), channel(0), channel(24)]
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn number(word: u32) -> f32 {
    f32::from_bits(word)
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn finite(values: &[f32]) -> bool {
    values.iter().all(|value| value.is_finite())
}

/// Accumulates vertices, closing a run whenever the sampled
/// texture changes, so consecutive shapes on one texture draw as
/// one call and the draw order is the frame's own.
struct Builder {
    vertices: Vec<Vertex>,
    runs: Vec<DrawRun>,
    texture: Option<TextureKey>,
    start: u32,
}

impl Builder {
    fn new() -> Self {
        Self {
            vertices: Vec::new(),
            runs: Vec::new(),
            texture: None,
            start: 0,
        }
    }

    /// Whether `count` more vertices stay under the cap.
    fn fits(&self, count: usize) -> bool {
        self.vertices.len() + count <= MAX_VERTICES
    }

    fn begin(&mut self, texture: Option<TextureKey>) {
        if self.texture != texture {
            self.close();
            self.texture = texture;
            self.start = self.vertices.len() as u32;
        }
    }

    fn close(&mut self) {
        let count = self.vertices.len() as u32 - self.start;
        if count > 0 {
            self.runs.push(DrawRun {
                first: self.start,
                count,
                texture: self.texture,
            });
        }
        self.start = self.vertices.len() as u32;
    }

    fn vertex(&mut self, at: [f32; 2], rgba: [f32; 4], uv: [f32; 2]) {
        self.vertices.push(Vertex {
            position: at,
            color: rgba,
            uv,
        });
    }

    fn tri(&mut self, a: Vertex, b: Vertex, c: Vertex) {
        self.vertices.extend([a, b, c]);
    }
}

fn clip(x: f32, y: f32, dp: [f32; 2]) -> [f32; 2] {
    [2.0 * x / dp[0] - 1.0, 2.0 * y / dp[1] - 1.0]
}

fn point(x: f32, y: f32, rgba: [f32; 4], dp: [f32; 2]) -> Vertex {
    Vertex {
        position: clip(x, y, dp),
        color: rgba,
        uv: [0.0, 0.0],
    }
}

/// The quad of corners `tl, tr, br, bl` as two triangles.
fn quad(out: &mut Builder, corners: [Vertex; 4]) {
    let [tl, tr, br, bl] = corners;
    out.tri(tl, tr, br);
    out.tri(tl, br, bl);
}

/// One filled disc as a triangle fan around its centre.
fn disc(out: &mut Builder, x: f32, y: f32, radius: f32, rgba: [f32; 4], dp: [f32; 2]) {
    let center = point(x, y, rgba, dp);
    let rim = |i: usize| {
        let angle = std::f32::consts::TAU * i as f32 / SEGMENTS as f32;
        point(x + radius * angle.cos(), y + radius * angle.sin(), rgba, dp)
    };
    for i in 0..SEGMENTS {
        out.tri(center, rim(i), rim(i + 1));
    }
}

fn rect(out: &mut Builder, place: [f32; 4], radius: f32, rgba: [f32; 4], dp: [f32; 2]) {
    let (x, y, w, h) = (place[0], place[1], place[2], place[3]);
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    // A NaN radius takes the plain path, like a dead one.
    let r = if radius > 0.0 {
        radius.min(w / 2.0).min(h / 2.0)
    } else {
        0.0
    };
    if r == 0.0 {
        quad(
            out,
            [
                point(x, y, rgba, dp),
                point(x + w, y, rgba, dp),
                point(x + w, y + h, rgba, dp),
                point(x, y + h, rgba, dp),
            ],
        );
        return;
    }
    // A rounded rect is convex: fan its sampled boundary about
    // its centre — inside the fence, corners quarter by quarter.
    let corners = [
        (x + r, y + r, std::f32::consts::PI),
        (x + w - r, y + r, -std::f32::consts::FRAC_PI_2),
        (x + w - r, y + h - r, 0.0),
        (x + r, y + h - r, std::f32::consts::FRAC_PI_2),
    ];
    let mut rim = Vec::with_capacity(4 * (CORNER_SEGMENTS + 1));
    for (cx, cy, start) in corners {
        for i in 0..=CORNER_SEGMENTS {
            let angle = start + std::f32::consts::FRAC_PI_2 * i as f32 / CORNER_SEGMENTS as f32;
            rim.push(point(cx + r * angle.cos(), cy + r * angle.sin(), rgba, dp));
        }
    }
    let center = point(x + w / 2.0, y + h / 2.0, rgba, dp);
    for i in 0..rim.len() {
        out.tri(center, rim[i], rim[(i + 1) % rim.len()]);
    }
}

fn line(out: &mut Builder, ends: [[f32; 2]; 2], width: f32, rgba: [f32; 4], dp: [f32; 2]) {
    let (x1, y1, x2, y2) = (ends[0][0], ends[0][1], ends[1][0], ends[1][1]);
    if width <= 0.0 {
        return;
    }
    // The Java painter strokes with round caps: a quad for the
    // shaft and a disc on each end (a dot when the ends meet).
    let (dx, dy) = (x2 - x1, y2 - y1);
    let length = dx.hypot(dy);
    if length > 0.0 {
        let (nx, ny) = (-dy / length * width / 2.0, dx / length * width / 2.0);
        quad(
            out,
            [
                point(x1 + nx, y1 + ny, rgba, dp),
                point(x2 + nx, y2 + ny, rgba, dp),
                point(x2 - nx, y2 - ny, rgba, dp),
                point(x1 - nx, y1 - ny, rgba, dp),
            ],
        );
    }
    disc(out, x1, y1, width / 2.0, rgba, dp);
    if length > 0.0 {
        disc(out, x2, y2, width / 2.0, rgba, dp);
    }
}

/// Whether the source rect lies in a `columns` by `rows` image.
/// The sums are not made, so a rect whose origin plus size would
/// overflow is refused, not wrapped (as `Painter.inside`).
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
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

fn sprite(
    out: &mut Builder,
    place: [f32; 4],
    uvs: [[f32; 2]; 4],
    rotation: f32,
    tint: [f32; 4],
    dp: [f32; 2],
) {
    let (x, y, w, h) = (place[0], place[1], place[2], place[3]);
    // With a negative `w` the drawn bounds are `[x, x - w]`, so
    // the centre uses the absolute size either way (as the
    // painter's). The corners carry their uvs with them, which
    // is what mirrors a negative width.
    let centre = [x + w.abs() / 2.0, y + h.abs() / 2.0];
    let corners = [[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
    let mut placed = [point(0.0, 0.0, tint, dp); 4];
    for (vertex, (corner, uv)) in placed.iter_mut().zip(corners.iter().zip(uvs.iter())) {
        let turned = if rotation == 0.0 {
            *corner
        } else {
            turn(*corner, centre, rotation)
        };
        vertex.position = clip(turned[0], turned[1], dp);
        vertex.uv = *uv;
    }
    quad(out, placed);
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
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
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
/// as the Java painter draws nothing for them either.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub fn decode(frame: &Frame, dp: [f32; 2]) -> Batch {
    let words = &frame.words;
    let mut batch = Batch {
        clear: [0.0, 0.0, 0.0, 1.0],
        ..Batch::default()
    };
    if !(dp[0] > 0.0 && dp[1] > 0.0 && dp[0].is_finite() && dp[1].is_finite()) {
        batch.unsupported = Some(Unsupported::Truncated);
        return batch;
    }
    let mut out = Builder::new();
    let mut hud_bytes = 0usize;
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
                    batch.unsupported = Some(Unsupported::TranslucentClear);
                    break 'words;
                }
                batch.clear = color(c);
                out = Builder::new();
                batch.texts.clear();
                hud_bytes = 0;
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
                    let radius = if r.is_finite() { r.max(0.0) } else { 0.0 };
                    let needed = if radius > 0.0 {
                        3 * 4 * (CORNER_SEGMENTS + 1)
                    } else {
                        6
                    };
                    if !out.fits(needed) {
                        batch.unsupported = Some(Unsupported::TooManyVertices);
                        break 'words;
                    }
                    out.begin(None);
                    rect(&mut out, [x, y, w, h], radius, color(c), dp);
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
                    if !out.fits(3 * SEGMENTS) {
                        batch.unsupported = Some(Unsupported::TooManyVertices);
                        break 'words;
                    }
                    out.begin(None);
                    disc(&mut out, x, y, r, color(c), dp);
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
                    if !out.fits(6 + 6 * SEGMENTS) {
                        batch.unsupported = Some(Unsupported::TooManyVertices);
                        break 'words;
                    }
                    out.begin(None);
                    line(
                        &mut out,
                        [[values[0], values[1]], [values[2], values[3]]],
                        values[4],
                        color(c),
                        dp,
                    );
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
                    batch.unsupported = Some(Unsupported::Polygon);
                    break 'words;
                }
                let points: Vec<[f32; 2]> = raw
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|pair| [number(pair[0]), number(pair[1])])
                    .collect();
                let rgba = color(c);
                if !points.iter().flatten().all(|value| value.is_finite()) {
                    at += 3 + count;
                    continue 'words;
                }
                match triangulate(&points) {
                    Some(triangles) => {
                        if !out.fits(3 * triangles.len()) {
                            batch.unsupported = Some(Unsupported::TooManyVertices);
                            break 'words;
                        }
                        out.begin(None);
                        for tri in triangles {
                            for p in tri {
                                out.vertex(clip(p[0], p[1], dp), rgba, [0.0, 0.0]);
                            }
                        }
                    }
                    None => {
                        batch.unsupported = Some(Unsupported::Polygon);
                        break 'words;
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
                if finite(&[x, y, size, anchor]) {
                    if batch.texts.len() >= MAX_TEXTS {
                        batch.unsupported = Some(Unsupported::TooManyTexts);
                        break 'words;
                    }
                    let mut bytes = Vec::with_capacity(len);
                    for chunk in words[at + 7..end].iter() {
                        bytes.extend_from_slice(&chunk.to_le_bytes());
                    }
                    bytes.truncate(len);
                    let text = String::from_utf8_lossy(&bytes).into_owned();
                    // The overlay payload line for this text, as
                    // `vulkan.rs` formats it (newlines become
                    // spaces, same length): past the budget the
                    // whole frame is Java's, not a cut-off HUD.
                    let clean: String = text
                        .chars()
                        .map(|ch| if ch == '\n' || ch == '\r' { ' ' } else { ch })
                        .collect();
                    let line = format!("{} {} {} {} {} {}\n", x, y, size, anchor, c as i32, clean);
                    if hud_bytes + line.len() > HUD_BYTES {
                        batch.unsupported = Some(Unsupported::TooManyTexts);
                        break 'words;
                    }
                    hud_bytes += line.len();
                    batch.texts.push(HudText {
                        x,
                        y,
                        size,
                        anchor,
                        color: c,
                        text,
                    });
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
                if !out.fits(6) {
                    batch.unsupported = Some(Unsupported::TooManyVertices);
                    break 'words;
                }
                let key = TextureKey::of(id, &image);
                let (cols, rows) = (columns as f32, rows as f32);
                let u0 = source[0] as f32 / cols;
                let u1 = (source[0] + source[2]) as f32 / cols;
                let v0 = source[1] as f32 / rows;
                let v1 = (source[1] + source[3]) as f32 / rows;
                out.begin(Some(key));
                sprite(
                    &mut out,
                    place,
                    [[u0, v0], [u1, v0], [u1, v1], [u0, v1]],
                    rotation,
                    color(fields[13]),
                    dp,
                );
                at += 14;
            }
            8 => {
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
    batch.vertices = out.vertices;
    batch.runs = out.runs;
    batch
}

/// Consecutive churned frames allowed before the GPU path gives
/// up for the session. A frame churns when it evicts a texture
/// and uploads a new one; a run of churned frames means the
/// working set does not fit the cache, and re-uploading every
/// frame would thrash the device instead of drawing.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) const THRASH_LIMIT: u32 = 8;

/// Counts consecutive churned frames (see `THRASH_LIMIT`).
/// `note` answers whether the limit was reached with this frame;
/// a clean frame resets the count.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
#[derive(Default)]
pub struct ThrashGuard {
    consecutive: u32,
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
impl ThrashGuard {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn note(&mut self, churned: bool) -> bool {
        if churned {
            self.consecutive += 1;
            self.consecutive >= THRASH_LIMIT
        } else {
            self.consecutive = 0;
            false
        }
    }
}

/// The renderer's texture bookkeeping, pure: which keys are held,
/// what they cost, and which must go before a new one fits. The
/// handles live in `vulkan.rs`, which destroys what this names and
/// inserts only after an upload succeeded, so the two never drift.
/// Eviction runs before a frame is recorded and after the fence of
/// the frame before it was waited, so no texture a frame in flight
/// samples is ever named here; the caller also protects every key
/// the frame about to be drawn samples.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub struct TextureCache {
    entries: Vec<CacheEntry>,
    clock: u64,
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
struct CacheEntry {
    key: TextureKey,
    bytes: usize,
    last: u64,
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
impl Default for TextureCache {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
impl TextureCache {
    pub(crate) fn new() -> Self {
        Self {
            entries: Vec::new(),
            clock: 0,
        }
    }

    pub(crate) fn contains(&self, key: TextureKey) -> bool {
        self.entries.iter().any(|entry| entry.key == key)
    }

    /// Marks `key` as just used. `false` when it is not held.
    pub(crate) fn touch(&mut self, key: TextureKey) -> bool {
        self.clock += 1;
        match self.entries.iter_mut().find(|entry| entry.key == key) {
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
    pub(crate) fn plan_insert(
        &self,
        key: TextureKey,
        bytes: usize,
        protected: &[TextureKey],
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
        let mut evict = Vec::new();
        let mut held_bytes = self.total_bytes();
        let mut held_count = self.entries.len();
        let mut candidates: Vec<&CacheEntry> = self
            .entries
            .iter()
            .filter(|entry| !protected.contains(&entry.key))
            .collect();
        candidates.sort_by_key(|entry| entry.last);
        for entry in candidates {
            if held_count < MAX_TEXTURES && held_bytes + bytes <= MAX_TEXTURE_BYTES {
                break;
            }
            evict.push(entry.key);
            held_bytes -= entry.bytes;
            held_count -= 1;
        }
        if held_count < MAX_TEXTURES && held_bytes + bytes <= MAX_TEXTURE_BYTES {
            Some(evict)
        } else {
            None
        }
    }

    pub(crate) fn insert(&mut self, key: TextureKey, bytes: usize) {
        self.clock += 1;
        let last = self.clock;
        self.entries.push(CacheEntry { key, bytes, last });
    }

    pub(crate) fn remove(&mut self, key: TextureKey) -> bool {
        let at = self.entries.iter().position(|entry| entry.key == key);
        match at {
            Some(at) => {
                self.entries.remove(at);
                true
            }
            None => false,
        }
    }

    pub(crate) fn clear(&mut self) {
        self.entries.clear();
        self.clock = 0;
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    pub(crate) fn total_bytes(&self) -> usize {
        self.entries.iter().map(|entry| entry.bytes).sum()
    }

    /// The bytes an image of a key costs on the GPU.
    pub(crate) fn key_bytes(key: TextureKey) -> usize {
        key.bytes()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Arc;
    use std::sync::atomic::AtomicUsize;

    use super::{
        Batch, DrawRun, MAX_POLYGON_POINTS, MAX_TEXTURES, MAX_VERTICES, THRASH_LIMIT, TextureCache,
        TextureKey, ThrashGuard, Turn, Unsupported, decode, triangulate,
    };
    use crate::image::Image;
    use crate::surface::Frame;

    const DP: [f32; 2] = [100.0, 100.0];
    const RED: u32 = 0xFFFF_0000;

    fn word(x: f32) -> u32 {
        x.to_bits()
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

    #[test]
    fn a_plain_rect_is_a_quad_of_six() {
        let batch = decode(&frame(rect_words(10.0, 20.0, 30.0, 40.0, 0.0)), DP);
        assert_eq!(batch.unsupported, None);
        assert_eq!(batch.vertices.len(), 6);
        assert_eq!(runs(&batch), vec![(0, 6, None)]);
        // (10,20)->(-0.8,-0.6) and (40,60)->(-0.2,0.2): y grows down.
        let at = |i: usize| batch.vertices[i].position;
        let near2 =
            |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6;
        assert!(near2(at(0), [-0.8, -0.6]), "{:?}", at(0));
        assert!(near2(at(1), [-0.2, -0.6]), "{:?}", at(1));
        assert!(near2(at(2), [-0.2, 0.2]), "{:?}", at(2));
        assert!(near2(at(3), [-0.8, -0.6]), "{:?}", at(3));
        assert!(near2(at(5), [-0.8, 0.2]), "{:?}", at(5));
        assert_eq!(batch.vertices[0].color, [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(batch.vertices[0].uv, [0.0, 0.0]);
    }

    #[test]
    fn dead_rects_and_nonfinite_shapes_draw_nothing() {
        for words in [
            rect_words(10.0, 10.0, -5.0, 10.0, 0.0),
            rect_words(10.0, 10.0, 10.0, 0.0, 0.0),
            rect_words(f32::NAN, 10.0, 10.0, 10.0, 0.0),
            vec![3, word(50.0), word(50.0), word(-2.0), RED],
        ] {
            let batch = decode(&frame(words), DP);
            assert_eq!(batch.unsupported, None);
            assert!(batch.vertices.is_empty());
            assert!(batch.runs.is_empty());
        }
    }

    #[test]
    fn a_rounded_rect_fans_its_boundary_and_clamps_its_radius() {
        let plain = decode(&frame(rect_words(0.0, 0.0, 100.0, 100.0, 0.0)), DP);
        let rounded = decode(&frame(rect_words(10.0, 10.0, 80.0, 80.0, 500.0)), DP);
        assert_eq!(plain.vertices.len(), 6);
        assert!(rounded.vertices.len() > 6);
        // Radius clamped to half the side: every fanned point stays
        // inside the rect's clip box, and the centre is a vertex.
        for vertex in &rounded.vertices {
            assert!(vertex.position[0].abs() <= 0.8 + 1e-6);
            assert!(vertex.position[1].abs() <= 0.8 + 1e-6);
        }
    }

    #[test]
    fn a_line_is_a_shaft_with_two_round_caps() {
        let words = vec![
            4,
            word(10.0),
            word(50.0),
            word(90.0),
            word(50.0),
            word(10.0),
            RED,
        ];
        let batch = decode(&frame(words), DP);
        assert_eq!(batch.unsupported, None);
        // Shaft quad, then a cap disc (24 triangles) on each end.
        assert_eq!(batch.vertices.len(), 6 + 2 * 3 * 24);
        // The first cap is centred on the line's start.
        assert_eq!(batch.vertices[6].position, [-0.8, 0.0]);
        // A point line is its dot.
        let dot = vec![
            4,
            word(50.0),
            word(50.0),
            word(50.0),
            word(50.0),
            word(10.0),
            RED,
        ];
        let batch = decode(&frame(dot), DP);
        assert_eq!(batch.vertices.len(), 3 * 24);
    }

    #[test]
    fn a_circle_is_a_disc_and_clear_restarts_the_frame() {
        let mut words = rect_words(0.0, 0.0, 10.0, 10.0, 0.0);
        words.extend([1, 0xFF00_00FF]);
        words.extend([3, word(50.0), word(50.0), word(25.0), RED]);
        let batch = decode(&frame(words), DP);
        assert_eq!(batch.clear, [0.0, 0.0, 1.0, 1.0]);
        assert_eq!(batch.vertices.len(), 3 * 24);
        assert_eq!(runs(&batch), vec![(0, (3 * 24) as u32, None)]);
    }

    #[test]
    fn polygons_triangulate_concave_shapes_and_reject_crossed_ones() {
        let poly = |points: &[f32]| {
            let mut words = vec![5, RED, points.len() as u32];
            words.extend(points.iter().map(|value| word(*value)));
            decode(&frame(words), DP)
        };
        // One triangle.
        let batch = poly(&[10.0, 10.0, 90.0, 10.0, 10.0, 90.0]);
        assert_eq!(batch.vertices.len(), 3);
        // A concave chevron: 5 points -> 3 triangles, none lost.
        let chevron = [10.0, 10.0, 90.0, 10.0, 50.0, 50.0, 90.0, 90.0, 10.0, 90.0];
        let batch = poly(&chevron);
        assert_eq!(batch.unsupported, None);
        assert_eq!(batch.vertices.len(), 9);
        // The triangles' dp area is the polygon's (shoelace).
        let area = |points: &[[f32; 2]]| {
            let mut sum = 0.0;
            for pair in points.windows(2) {
                sum += pair[0][0] * pair[1][1] - pair[1][0] * pair[0][1];
            }
            sum.abs() / 2.0
        };
        let to_dp = |vertices: &[super::Vertex]| -> Vec<[f32; 2]> {
            vertices
                .iter()
                .map(|v| [(v.position[0] + 1.0) * 50.0, (v.position[1] + 1.0) * 50.0])
                .collect()
        };
        let mut total = 0.0;
        for tri in to_dp(&batch.vertices).as_chunks::<3>().0 {
            total += area(&[tri[0], tri[1], tri[2], tri[0]]);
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
        assert_eq!(poly(&[0.0, 0.0, 5.0, 0.0, 10.0, 0.0]).vertices.len(), 0);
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
        let batch = decode(&frame(polygon_words(&points)), DP);
        assert_eq!(batch.unsupported, Some(Unsupported::Polygon));
        assert!(batch.vertices.is_empty());
    }

    #[test]
    fn a_polygon_at_the_point_cap_triangulates_fully() {
        let points = convex_points(MAX_POLYGON_POINTS);
        let batch = decode(&frame(polygon_words(&points)), DP);
        assert_eq!(batch.unsupported, None);
        assert_eq!(
            batch.vertices.len(),
            (MAX_POLYGON_POINTS - 2) * 3,
            "every ear but the last triangle"
        );
    }

    #[test]
    fn a_pentagram_crosses_itself_so_it_is_javas() {
        let ring = convex_points(5);
        let star: Vec<[f32; 2]> = [0, 2, 4, 1, 3].map(|i| ring[i]).to_vec();
        let batch = decode(&frame(polygon_words(&star)), DP);
        assert_eq!(batch.unsupported, Some(Unsupported::Polygon));
    }

    #[test]
    fn any_translucent_clear_is_javas_an_opaque_one_anywhere_is_not() {
        // After shapes, and opening the frame alike: Java blends
        // a translucent clear over what is on the screen (the
        // previous frame for an opening one), a render-pass
        // clear replaces it.
        let mut words = rect_words(10.0, 10.0, 20.0, 20.0, 0.0);
        words.extend([1, 0x80FF_0000]);
        let batch = decode(&frame(words), DP);
        assert_eq!(batch.unsupported, Some(Unsupported::TranslucentClear));
        let mut words = vec![1, 0x80FF_0000];
        words.extend(rect_words(10.0, 10.0, 20.0, 20.0, 0.0));
        let batch = decode(&frame(words), DP);
        assert_eq!(batch.unsupported, Some(Unsupported::TranslucentClear));
        // An opaque clear mid-frame still restarts the frame.
        let mut words = rect_words(10.0, 10.0, 20.0, 20.0, 0.0);
        words.extend([1, 0xFF00_00FF]);
        let batch = decode(&frame(words), DP);
        assert_eq!(batch.unsupported, None);
        assert!(batch.vertices.is_empty());
        assert_eq!(batch.clear, [0.0, 0.0, 1.0, 1.0]);
    }

    #[test]
    fn texture_keys_stop_one_past_the_cache_cap() {
        let runs: Vec<DrawRun> = (0..30)
            .map(|i| DrawRun {
                first: 0,
                count: 6,
                texture: Some(key(i, i as u64, 10, 10)),
            })
            .collect();
        let batch = Batch {
            runs,
            ..Batch::default()
        };
        assert_eq!(batch.texture_keys().len(), MAX_TEXTURES + 1);
    }

    #[test]
    fn nine_texts_is_javas_whole_eight_are_the_huds() {
        let mut words = Vec::new();
        for i in 0..9 {
            crate::canvas::text(&mut words, [1.0, 2.0, 3.0, 0.0], RED, &format!("t{i}"));
        }
        let batch = decode(&frame(words), DP);
        assert_eq!(batch.unsupported, Some(Unsupported::TooManyTexts));
        // Eight fit the overlay exactly as before.
        let mut words = Vec::new();
        for i in 0..8 {
            crate::canvas::text(&mut words, [1.0, 2.0, 3.0, 0.0], RED, &format!("t{i}"));
        }
        let batch = decode(&frame(words), DP);
        assert_eq!(batch.unsupported, None);
        assert_eq!(batch.texts.len(), 8);
    }

    #[test]
    fn a_text_past_the_hud_payload_budget_is_javas_whole() {
        let mut words = Vec::new();
        crate::canvas::text(&mut words, [1.0, 2.0, 3.0, 0.0], RED, &"x".repeat(2100));
        let batch = decode(&frame(words), DP);
        assert_eq!(batch.unsupported, Some(Unsupported::TooManyTexts));
        // Two lines that pass it only together are refused too.
        let mut words = Vec::new();
        for _ in 0..2 {
            crate::canvas::text(&mut words, [1.0, 2.0, 3.0, 0.0], RED, &"x".repeat(1100));
        }
        let batch = decode(&frame(words), DP);
        assert_eq!(batch.unsupported, Some(Unsupported::TooManyTexts));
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
        let batch = decode(&frame(polygon_words(&points)), DP);
        assert_eq!(batch.unsupported, Some(Unsupported::Polygon));
    }

    #[test]
    fn the_thrash_guard_trips_on_consecutive_churn_and_resets_clean() {
        let mut guard = ThrashGuard::new();
        for _ in 0..THRASH_LIMIT - 1 {
            assert!(!guard.note(true));
        }
        assert!(
            guard.note(true),
            "the {THRASH_LIMIT}th churned frame in a row"
        );
        let mut guard = ThrashGuard::new();
        for _ in 0..3 {
            assert!(!guard.note(true));
        }
        assert!(!guard.note(false), "a clean frame resets the count");
        for _ in 0..THRASH_LIMIT - 1 {
            assert!(!guard.note(true));
        }
    }

    #[test]
    fn a_sprite_turned_and_mirrored_at_once() {
        let image = image(4, &[0xFFFF_FFFF; 8]);
        // Negative width mirrors; a quarter turn then rotates the
        // mirrored quad about its centre (40, 20): corner (30,10)
        // lands at (50,10), carrying its uv (0,0) with it.
        let words = sprite_words(
            7,
            4,
            2,
            [0, 0, 4, 2],
            [30.0, 10.0, -20.0, 20.0],
            90.0,
            0xFFFF_FFFF,
        );
        let batch = decode(&frame_with(words, &[(7, image)]), DP);
        assert_eq!(batch.unsupported, None);
        let near = |vertex: &super::Vertex, want: [f32; 2]| {
            (vertex.position[0] - want[0]).abs() < 1e-5
                && (vertex.position[1] - want[1]).abs() < 1e-5
        };
        assert!(
            near(&batch.vertices[0], [0.0, -0.8]),
            "{:?}",
            batch.vertices[0]
        );
        assert_eq!(batch.vertices[0].uv, [0.0, 0.0]);
        assert!(
            near(&batch.vertices[1], [0.0, -1.2]),
            "{:?}",
            batch.vertices[1]
        );
        assert_eq!(batch.vertices[1].uv, [1.0, 0.0]);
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
            let batch = decode(&frame_with(words, &[(7, image.clone())]), DP);
            assert_eq!(batch.unsupported, None);
            assert!(batch.vertices.is_empty());
        }
    }

    #[test]
    fn text_is_captured_for_the_hud_not_drawn() {
        let mut words = vec![6, word(1.0), word(2.0), word(3.0), word(0.5), RED, 2];
        words.push(u32::from_le_bytes([b'h', b'i', 0, 0]));
        let batch = decode(&frame(words), DP);
        assert_eq!(batch.unsupported, None);
        assert_eq!(batch.texts.len(), 1);
        assert_eq!(batch.texts[0].text, "hi");
        assert!(batch.vertices.is_empty());
    }

    #[test]
    fn a_sprite_key_uvs_and_quarter_turn() {
        let image = image(4, &[0xFFFF_FFFF; 8]);
        let words = sprite_words(7, 4, 2, [1, 0, 2, 2], [10.0, 10.0, 20.0, 20.0], 90.0, RED);
        let want = TextureKey::of(7, &image);
        let batch = decode(&frame_with(words, &[(7, image)]), DP);
        assert_eq!(batch.unsupported, None, "{batch:?}");
        assert_eq!(batch.vertices.len(), 6);
        let key = want;
        assert_eq!(runs(&batch), vec![(0, 6, Some(key))]);
        // Source rect (1,0,2,2) of a 4x2 image: u 0.25..0.75, v 0..1.
        assert_eq!(batch.vertices[0].uv, [0.25, 0.0]);
        assert_eq!(batch.vertices[1].uv, [0.75, 0.0]);
        assert_eq!(batch.vertices[2].uv, [0.75, 1.0]);
        // Tint rides as the vertex color.
        assert_eq!(batch.vertices[0].color, [1.0, 0.0, 0.0, 1.0]);
        // A quarter turn clockwise about (20,20) dp sends the rect's
        // top-left (10,10) to its top-right (30,10): clip ( -0.4, -0.8 ).
        let near = |vertex: &super::Vertex, want: [f32; 2]| {
            (vertex.position[0] - want[0]).abs() < 1e-5
                && (vertex.position[1] - want[1]).abs() < 1e-5
        };
        assert!(
            near(&batch.vertices[0], [-0.4, -0.8]),
            "{:?}",
            batch.vertices[0]
        );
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
        let batch = decode(&frame_with(words, &[(7, image.clone())]), DP);
        assert_eq!(batch.unsupported, None);
        let want = key(7, token, 4, 2);
        assert_eq!(runs(&batch), vec![(0, 12, Some(want))]);
        // Negative width mirrors: the first corner sits at x=30 dp
        // (clip -0.4) carrying u=0, its neighbour at x=10 (clip -0.8)
        // carrying u=1.
        assert!((batch.vertices[0].position[0] + 0.4).abs() < 1e-6);
        assert!((batch.vertices[0].position[1] + 0.8).abs() < 1e-6);
        assert_eq!(batch.vertices[0].uv, [0.0, 0.0]);
        assert!((batch.vertices[1].position[0] + 0.8).abs() < 1e-6);
        assert_eq!(batch.vertices[1].uv, [1.0, 0.0]);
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
        let batch = decode(&frame_with(words, &[(7, image.clone())]), DP);
        assert_eq!(batch.unsupported, None);
        assert!(batch.vertices.is_empty());
        let words = sprite_words(
            9,
            4,
            2,
            [0, 0, 4, 2],
            [10.0, 10.0, 20.0, 20.0],
            0.0,
            0xFFFF_FFFF,
        );
        let batch = decode(&frame_with(words, &[(7, image)]), DP);
        assert_eq!(batch.unsupported, Some(Unsupported::ImageMissing));
    }

    #[test]
    fn unsupported_words_and_truncation_are_named() {
        assert_eq!(
            decode(&frame(vec![8, 0]), DP).unsupported,
            Some(Unsupported::Tree)
        );
        assert_eq!(
            decode(&frame(vec![99]), DP).unsupported,
            Some(Unsupported::Unknown(99))
        );
        assert_eq!(
            decode(&frame(vec![2, word(1.0)]), DP).unsupported,
            Some(Unsupported::Truncated)
        );
        assert_eq!(
            decode(&frame(rect_words(0.0, 0.0, 1.0, 1.0, 0.0)), [0.0, 10.0]).unsupported,
            Some(Unsupported::Truncated)
        );
    }

    #[test]
    fn a_frame_past_the_vertex_cap_is_java_s_whole() {
        let mut words = Vec::new();
        while words.len() < 3 * (MAX_VERTICES) {
            words.extend(rect_words(0.0, 0.0, 1.0, 1.0, 0.0));
        }
        let batch = decode(&frame(words), DP);
        assert_eq!(batch.unsupported, Some(Unsupported::TooManyVertices));
    }

    #[test]
    fn the_cache_evicts_lru_never_protected_and_stays_bounded() {
        let mut cache = TextureCache::new();
        let keys: Vec<_> = (0..MAX_TEXTURES as u32)
            .map(|id| key(id, id as u64, 10, 10))
            .collect();
        for (id, entry) in keys.iter().enumerate() {
            assert!(cache.plan_insert(*entry, 400, &[]).unwrap().is_empty());
            cache.insert(*entry, 400);
            assert_eq!(cache.len(), id + 1);
        }
        // Touch the oldest: the next insert must take the new oldest.
        assert!(cache.touch(keys[0]));
        let extra = key(99, 99, 10, 10);
        let evict = cache.plan_insert(extra, 400, &[keys[1]]).unwrap();
        assert_eq!(evict, vec![keys[2]]);
        for evicted in &evict {
            assert!(cache.remove(*evicted));
        }
        cache.insert(extra, 400);
        assert_eq!(cache.len(), MAX_TEXTURES);
        // Protecting everything held refuses the insert outright.
        let held: Vec<_> = (0..MAX_TEXTURES as u32)
            .map(|id| key(id, id as u64, 10, 10))
            .filter(|entry| cache.contains(*entry))
            .chain([extra])
            .collect();
        assert_eq!(cache.plan_insert(key(100, 100, 10, 10), 400, &held), None);
        // One texture past the byte cap is refused before it is held.
        assert_eq!(
            cache.plan_insert(key(101, 101, 10, 10), super::MAX_TEXTURE_BYTES + 4, &[]),
            None
        );
        assert_eq!(cache.plan_insert(key(102, 102, 10, 10), 0, &[]), None);
        cache.clear();
        assert_eq!(cache.len(), 0);
        assert_eq!(cache.total_bytes(), 0);
    }

    #[test]
    fn a_protected_set_past_the_cap_refuses_any_insert() {
        let mut cache = TextureCache::new();
        cache.insert(key(0, 0, 10, 10), 400);
        let protected: Vec<_> = (0..=MAX_TEXTURES as u32)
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
        let evict = cache.plan_insert(key(3, 3, 100, 100), half, &[]).unwrap();
        assert_eq!(evict, vec![big]);
        assert_eq!(TextureCache::key_bytes(key(3, 4, 5, 6)), 4 * 5 * 6);
    }
}
