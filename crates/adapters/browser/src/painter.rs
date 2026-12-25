//! What the page draws of a frame, and which images it keeps for it.

use micro_canvas::frame::Frame;
use micro_canvas::gpu::{
    Area, Batch, DrawRun, MAX_TEXTURES, Part, Quad, Refused, TextureCache, TextureKey, decode,
};
use micro_canvas::image::Image;
use micro_canvas::letters::Unwritten;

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

/// The GPU as the page gives it.
pub trait Gpu {
    /// Keeps an image, of red, green, blue and alpha.
    fn keep(&mut self, texture: u32, sides: [u32; 2], pixels: &[[u8; 4]]);
    fn drop(&mut self, texture: u32);
    fn draw(&mut self, clear: [f32; 4], quads: &[Quad], runs: &[Run]);
    /// Says that a frame has something which is not drawn.
    fn warn(&mut self, what: &str);
}

#[derive(Default)]
pub struct Painter {
    cache: TextureCache,
    said: Vec<String>,
}

fn number(key: TextureKey) -> u32 {
    key.token as u32
}

fn bytes(image: &Image) -> Vec<[u8; 4]> {
    let swap = |[blue, green, red, alpha]: [u8; 4]| [red, green, blue, alpha];
    let pixels = image.pixels.iter();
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
        let batch = decode(frame, area, Refused::IsLeftOut, |_, _, _| {
            Err(Unwritten::Never)
        });
        for why in batch.unsupported.iter().chain(&batch.left_out) {
            self.warn(gpu, format!("not drawn: {why:?}"));
        }
        self.keep_images(gpu, frame, &batch);
        let shown = batch
            .runs
            .iter()
            .filter(|run| run.texture.is_none_or(|key| self.cache.touch(key)));
        let runs: Vec<Run> = shown.map(run).collect();
        gpu.draw(batch.clear, &batch.quads, &runs);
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
            gpu.keep(
                number(*key),
                [key.columns, key.rows],
                &bytes(&frame.images[&key.id]),
            );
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

    use super::*;

    #[derive(Default)]
    struct Fake {
        kept: Vec<(u32, [u32; 2], Vec<[u8; 4]>)>,
        dropped: Vec<u32>,
        runs: Vec<Run>,
        said: Vec<String>,
    }

    impl Gpu for Fake {
        fn keep(&mut self, texture: u32, sides: [u32; 2], pixels: &[[u8; 4]]) {
            self.kept.push((texture, sides, pixels.to_vec()));
        }

        fn drop(&mut self, texture: u32) {
            self.dropped.push(texture);
        }

        fn draw(&mut self, _: [f32; 4], _: &[Quad], runs: &[Run]) {
            self.runs = runs.to_vec();
        }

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
        assert_eq!(gpu.kept, [(first, [1, 1], vec![[0x40, 0x20, 0x10, 0x80]])]);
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
    fn a_shape_that_is_not_drawn_is_said_once_and_leaves_the_others() {
        let (mut gpu, mut painter) = (Fake::default(), Painter::default());
        let numbers = |list: &[f32]| list.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
        let mut words = vec![POLYGON, 0, 8];
        words.extend(numbers(&[0.0, 0.0, 9.0, 9.0, 9.0, 0.0, 0.0, 9.0]));
        frame::text(&mut words, [0.0, 9.0, 9.0, 0.0], 0, "x");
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
