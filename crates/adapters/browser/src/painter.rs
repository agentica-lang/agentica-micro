//! What the page draws of a frame, and which images it keeps for it: those of
//! the program, and one with the texts (`letters.rs` of micro-canvas). The same
//! for its meshes.

use std::collections::BTreeMap;
use std::sync::{Arc, Weak};

use micro_canvas::gpu::{
    Area, Batch, DrawRun, MAX_TEXTURES, Part, Quad, Refused, TextureCache, TextureKey, decode_with,
};
use micro_canvas::letters::{Letters, Pen};
use micro_canvas::mesh::Mesh;
use micro_canvas::scene::{self, Drawn, Frame, Instance, Uniforms};

/// The quads from `first` on, drawn in one call.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Run {
    pub first: u32,
    pub count: u32,
    /// The number of an image, or 0.
    pub texture: u32,
    /// The place of a program in the list of the page.
    pub program: u32,
    pub vertex: u32,
    pub vertices: u32,
}

const _: () = assert!(size_of::<Run>() == 24);

/// The GPU as the page gives it, with the pen that writes its texts.
pub trait Gpu: Pen {
    /// Makes room for an image, which is clear.
    fn keep(&mut self, texture: u32, sides: [u32; 2]);
    /// Puts pixels of red, green, blue and alpha in a part of it.
    fn copy(&mut self, texture: u32, at: [u32; 2], sides: [u32; 2], pixels: &[[u8; 4]]);
    fn drop(&mut self, texture: u32);
    fn clear(&mut self, color: [f32; 4]);
    fn draw(&mut self, quads: &[Quad], runs: &[Run]);
    fn keep_mesh(&mut self, number: u32, mesh: &Mesh);
    fn drop_mesh(&mut self, number: u32);
    /// Before `draw`, as they are under the shapes.
    fn draw_meshes(&mut self, view: &Uniforms, parts: &[Instance], runs: &[scene::Run]);
    /// Says that a frame has something which is not drawn.
    fn warn(&mut self, what: &str);
}

#[derive(Default)]
pub struct Painter {
    cache: TextureCache,
    letters: Letters,
    has_letters: bool,
    /// Those that the GPU has, until the program and the frames drop them.
    meshes: BTreeMap<u32, Weak<Mesh>>,
    said: Vec<String>,
}

fn number(key: TextureKey) -> u32 {
    key.token as u32
}

/// Of pixels in `0xAARRGGBB`.
fn bytes(pixels: &[u32]) -> Vec<[u8; 4]> {
    let swap = |[blue, green, red, alpha]: [u8; 4]| [red, green, blue, alpha];
    let pixels = pixels.iter();
    pixels.map(|pixel| swap(pixel.to_le_bytes())).collect()
}

fn run(run: &DrawRun) -> Run {
    let (vertex, vertices) = run.part.vertices();
    Run {
        first: run.first,
        count: run.count,
        texture: run.texture.map_or(0, number),
        program: match run.part {
            Part::Whole => 0,
            Part::Plain | Part::Middle => 1,
            Part::Rim => 2,
        },
        vertex,
        vertices,
    }
}

impl Painter {
    pub fn paint(&mut self, gpu: &mut impl Gpu, frame: &Frame, area: Area) {
        let batch = decode_with(
            &mut self.letters,
            Some(gpu),
            frame,
            area,
            Refused::IsLeftOut,
        );
        for why in batch.unsupported.iter().chain(&batch.left_out) {
            self.warn(gpu, format!("not drawn: {why:?}"));
        }
        self.keep_images(gpu, frame, &batch);
        self.keep_letters(gpu);
        let shown = batch.runs.iter().filter(|run| {
            let kept = |key| key == TextureKey::LETTERS || self.cache.touch(key);
            run.texture.is_none_or(kept)
        });
        let runs: Vec<Run> = shown.map(run).collect();
        gpu.clear(batch.clear);
        self.drop_dead_meshes(gpu);
        if let Some(scene) = &frame.scene {
            self.draw_meshes(gpu, scene, area);
        }
        gpu.draw(&batch.quads, &runs);
    }

    fn drop_dead_meshes(&mut self, gpu: &mut impl Gpu) {
        self.meshes.retain(|number, mesh| {
            let lives = mesh.strong_count() > 0;
            if !lives {
                gpu.drop_mesh(*number);
            }
            lives
        });
    }

    fn draw_meshes(&mut self, gpu: &mut impl Gpu, scene: &Drawn, area: Area) {
        for (number, mesh) in &scene.meshes {
            self.meshes.entry(*number).or_insert_with(|| {
                gpu.keep_mesh(*number, mesh);
                Arc::downgrade(mesh)
            });
        }
        let sides = area.dp.map(|side| (side * area.density).round() as u32);
        let (parts, runs) = scene.runs();
        gpu.draw_meshes(&scene.view.uniforms(area.turn, sides), &parts, &runs);
    }

    /// The page has a new GPU, with no image and no mesh yet.
    pub fn start_again(&mut self) {
        self.cache.clear();
        self.letters.clear();
        self.has_letters = false;
        self.meshes.clear();
    }

    fn keep_letters(&mut self, gpu: &mut impl Gpu) {
        const LETTERS: TextureKey = TextureKey::LETTERS;
        if self.letters.fresh.is_empty() {
            return;
        }
        if !self.has_letters {
            gpu.keep(number(LETTERS), [LETTERS.columns, LETTERS.rows]);
            self.has_letters = true;
        }
        for fresh in &self.letters.fresh {
            let count = fresh.size[0] * fresh.size[1];
            let pixels = bytes(&self.letters.pixels[fresh.offset..][..count]);
            let [at, size] = [fresh.at, fresh.size].map(|pair| pair.map(|side| side as u32));
            gpu.copy(number(LETTERS), at, size, &pixels);
        }
        self.letters.submitted(true);
    }

    /// Once for each thing, and not in each frame.
    fn warn(&mut self, gpu: &mut impl Gpu, what: String) {
        if !self.said.contains(&what) {
            gpu.warn(&what);
            self.said.push(what);
        }
    }

    /// Those that have no room are left out, with their sprites.
    fn keep_images(&mut self, gpu: &mut impl Gpu, frame: &Frame, batch: &Batch) {
        const TOO_MANY: &str = "not drawn: too many images in a frame";
        let mut keys = batch.texture_keys();
        if keys.len() > MAX_TEXTURES {
            keys.pop_last();
            self.warn(gpu, TOO_MANY.into());
        }
        for key in &keys {
            let cost = TextureCache::key_bytes(*key);
            if self.cache.touch(*key) {
                continue;
            }
            let Some(old) = self.cache.plan_insert(*key, cost, &keys) else {
                self.warn(gpu, TOO_MANY.into());
                continue;
            };
            for key in old {
                self.cache.remove(key);
                gpu.drop(number(key));
            }
            let sides = [key.columns, key.rows];
            gpu.keep(number(*key), sides);
            let pixels = bytes(&frame.images[&key.id].pixels);
            gpu.copy(number(*key), [0, 0], sides, &pixels);
            self.cache.insert(*key, cost);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::AtomicUsize;

    use micro_canvas::frame::{self, POLYGON, RECT, SPRITE};
    use micro_canvas::gpu::Turn;
    use micro_canvas::image::Image;
    use micro_canvas::letters::Measure;

    use super::*;

    #[derive(Default)]
    struct Fake {
        kept: Vec<u32>,
        copied: Vec<(u32, [u32; 2], [u8; 4])>,
        dropped: Vec<u32>,
        runs: Vec<Run>,
        /// How often each mesh came, and went.
        meshes: BTreeMap<u32, [u32; 2]>,
        said: Vec<String>,
    }

    /// Writes each letter as a white box, 400 wide.
    impl Pen for Fake {
        fn measure(&self, text: &str, size: f32, _: u32) -> Option<Measure> {
            Some(Measure {
                width: text.len() * 400,
                height: size as usize,
                ..Measure::default()
            })
        }

        fn pixels(&self, out: &mut [u32]) -> bool {
            out.fill(0x80FF_FFFF);
            true
        }
    }

    impl Gpu for Fake {
        fn keep(&mut self, texture: u32, _: [u32; 2]) {
            self.kept.push(texture);
        }

        fn copy(&mut self, texture: u32, _: [u32; 2], sides: [u32; 2], pixels: &[[u8; 4]]) {
            self.copied.push((texture, sides, pixels[0]));
        }

        fn drop(&mut self, texture: u32) {
            self.dropped.push(texture);
        }

        fn clear(&mut self, _: [f32; 4]) {}

        fn draw(&mut self, _: &[Quad], runs: &[Run]) {
            self.runs = runs.to_vec();
        }

        fn keep_mesh(&mut self, number: u32, _: &Mesh) {
            self.meshes.entry(number).or_default()[0] += 1;
        }

        fn drop_mesh(&mut self, number: u32) {
            self.meshes.entry(number).or_default()[1] += 1;
        }

        fn draw_meshes(&mut self, _: &Uniforms, _: &[Instance], _: &[scene::Run]) {}

        fn warn(&mut self, what: &str) {
            self.said.push(what.into());
        }
    }

    const AREA: Area = Area {
        dp: [100.0, 100.0],
        density: 1.0,
        turn: Turn::None,
    };

    fn sprites(images: &[Arc<Image>]) -> Frame {
        let mut frame = Frame::default();
        for (id, image) in (0..).zip(images) {
            let sides = [image.columns as u32, image.rows() as u32];
            frame.words.extend([SPRITE, id, sides[0], sides[1], 0, 0]);
            frame.words.extend(sides);
            let place = [1.0_f32, 2.0, 30.0, 40.0, 0.0];
            frame.words.extend(place.map(f32::to_bits));
            frame.words.push(u32::MAX);
            frame.images.insert(id, Arc::clone(image));
        }
        frame
    }

    #[test]
    fn an_image_is_kept_once_and_dropped_for_the_room_of_others() {
        let used = Arc::new(AtomicUsize::new(0));
        let image = |sides: i64, color| {
            let pixels = vec![color; (sides * sides) as usize];
            Arc::new(Image::from_argb(sides, sides, pixels, &used).unwrap())
        };
        let (mut gpu, mut painter) = (Fake::default(), Painter::default());
        let small = sprites(&[image(1, 0x8040_2010)]);
        painter.paint(&mut gpu, &small, AREA);
        painter.paint(&mut gpu, &small, AREA);
        let first = gpu.runs[0].texture;
        assert_eq!(gpu.copied, [(first, [1, 1], [0x40, 0x20, 0x10, 0x80])]);
        // Each takes 16 of the 24 MiB, and goes away with its frame.
        for _ in 0..2 {
            painter.paint(&mut gpu, &sprites(&[image(2048, 0)]), AREA);
        }
        assert_eq!((gpu.kept.len(), &gpu.dropped[..1]), (3, &[first][..]));
        assert_eq!(gpu.dropped.len(), 2);
        assert_eq!(gpu.said, Vec::<String>::new());
        let many: Vec<_> = (0..1100).map(|_| image(1, 0)).collect();
        for _ in 0..2 {
            painter.paint(&mut gpu, &sprites(&many), AREA);
            assert_eq!(gpu.runs.len(), 1024);
        }
        assert_eq!(gpu.kept.len(), 3 + 1024);
        assert_eq!(gpu.said, ["not drawn: too many images in a frame"]);
    }

    #[test]
    fn a_text_is_copied_once_until_the_image_is_full_or_the_gpu_is_new() {
        let (mut gpu, mut painter) = (Fake::default(), Painter::default());
        let text = |size: f64, text: &str| {
            let mut words = Vec::new();
            frame::text(&mut words, [0.0, 9.0, size, 0.0], u32::MAX, text);
            Frame::from(words)
        };
        for _ in 0..2 {
            painter.paint(&mut gpu, &text(9.0, "ab"), AREA);
            assert_eq!((gpu.runs.len(), gpu.runs[0].texture), (1, 1));
        }
        assert_eq!(gpu.kept, [1]);
        assert_eq!(gpu.copied, [(1, [800, 9], [0xFF, 0xFF, 0xFF, 0x80])]);
        // No room beside it, so the image starts again with this one.
        painter.paint(&mut gpu, &text(1015.0, "cd"), AREA);
        assert_eq!(
            (gpu.kept.len(), gpu.copied.len(), gpu.runs.len()),
            (1, 2, 1)
        );
        painter.start_again();
        painter.paint(&mut gpu, &text(9.0, "ab"), AREA);
        assert_eq!((&gpu.kept[..], gpu.copied.len()), (&[1, 1][..], 3));
        assert_eq!(gpu.said, Vec::<String>::new());
    }

    #[test]
    fn a_mesh_is_kept_until_nobody_has_it_or_the_gpu_is_new() {
        let bytes: Vec<u8> = [3_u32, 3]
            .into_iter()
            .chain([0, 0, 0, 0, 0, 1_f32.to_bits(), u32::MAX].repeat(3))
            .flat_map(u32::to_le_bytes)
            .chain([0; 6])
            .collect();
        let mesh = || Arc::new(Mesh::new(&bytes, &Arc::default()).unwrap());
        let (mut gpu, mut painter) = (Fake::default(), Painter::default());
        let shows = |meshes: &[(u32, &Arc<Mesh>)]| {
            let mut frame = Frame::default();
            let held = meshes.iter().map(|(id, mesh)| (*id, Arc::clone(mesh)));
            frame.scene.get_or_insert_default().meshes = held.collect();
            frame
        };
        let (one, two) = (mesh(), mesh());
        painter.paint(&mut gpu, &shows(&[(1, &one), (2, &two)]), AREA);
        painter.paint(&mut gpu, &shows(&[(1, &one)]), AREA);
        assert_eq!(gpu.meshes, [(1, [1, 0]), (2, [1, 0])].into());
        drop(two);
        painter.paint(&mut gpu, &Frame::default(), AREA);
        assert_eq!(gpu.meshes, [(1, [1, 0]), (2, [1, 1])].into());
        painter.start_again();
        painter.paint(&mut gpu, &shows(&[(1, &one)]), AREA);
        assert_eq!(gpu.meshes, [(1, [2, 0]), (2, [1, 1])].into());
    }

    #[test]
    fn a_shape_that_is_not_drawn_is_said_once_and_leaves_the_others() {
        let (mut gpu, mut painter) = (Fake::default(), Painter::default());
        let numbers = |list: &[f32]| list.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
        let mut words = vec![POLYGON, 0, 8];
        words.extend(numbers(&[0.0, 0.0, 9.0, 9.0, 9.0, 0.0, 0.0, 9.0]));
        frame::text(&mut words, [0.0, 9.0, 9.0, 0.0], 0, "too long");
        words.push(RECT);
        words.extend(numbers(&[0.0, 0.0, 9.0, 9.0, 0.0]));
        words.push(u32::MAX);
        for _ in 0..2 {
            painter.paint(&mut gpu, &Frame::from(words.clone()), AREA);
        }
        assert_eq!(gpu.said, ["not drawn: Polygon", "not drawn: Text"]);
        let (first, count) = (0, 1);
        let run = gpu.runs[0];
        assert_eq!((run.first, run.count, run.texture), (first, count, 0));
    }
}
