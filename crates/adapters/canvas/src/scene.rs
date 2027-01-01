//! The `Scene` host module (`boards/android/scene.agc`). Its meshes go into
//! the frame that `Canvas` makes, and the renderer draws them under the
//! shapes: the Java painter does not know them.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::sync::Arc;

use micro_hosted::heap;
use micro_ports::{HostCall, HostFunction, HostRegistry, HostReturn, HostType, HostValue};

use crate::canvas::{Canvas, Screen};
use crate::gpu::Turn;
use crate::mesh::{Mesh, Used};
use crate::space::{Camera, Place, Vector, unit};

/// What `Canvas` makes, with the meshes under its shapes.
pub type Frame = crate::frame::Frame<Drawn>;

pub const MESH_RESOURCE: &str = "Mesh";

/// The most parts of a frame: the renderer has room for so many.
pub const MAX_PARTS: usize = 1 << PART_BITS;
/// The bits of the number of a part that count it in its frame; the ones
/// above are the number of the frame.
const PART_BITS: u32 = 12;

const ARGUMENTS: &str = "unexpected arguments";
const NO_3D: &str =
    "3D starts with `AndroidCanvas.vulkan(true)`: draw only when `Scene.available()` is true";
const NO_SCENE: &str = "only the first VM has the screen";
const TOO_MANY: &str = "the frame has more than 4096 meshes";
const NO_PARENT: &str = "the parent is not a mesh of this frame";
const CAMERA: &str = "a camera needs finite numbers and to look at a point away from it";
const DEGREES: &str = "a camera sees 1.0 to 170.0 degrees";
const LIGHT: &str = "a light needs a direction with a length";
const ALPHA: &str = "the alpha of a color of `Scene` is 0xFF";

type Call = Result<HostCall, &'static str>;
type Handler<'a> = dyn Fn(Vec<HostValue>) -> Call + 'a;

/// The camera and the light, which stay from one frame to the next.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub camera: Camera,
    pub to_sun: Vector,
    pub sun: u32,
    pub ambient: u32,
}

impl Default for View {
    fn default() -> Self {
        Self {
            camera: Camera {
                eye: [0.0, 5.0, 10.0],
                ahead: unit([0.0, -5.0, -10.0]).unwrap_or_default(),
                degrees: 60.0,
            },
            to_sun: unit([1.0, 3.0, 2.0]).unwrap_or_default(),
            sun: 0xFFB0_B0B0,
            ambient: 0xFF60_6060,
        }
    }
}

#[derive(Debug, PartialEq)]
struct Part {
    mesh: u32,
    place: Place,
    tint: u32,
}

/// The meshes of one frame.
#[derive(Debug, Default, PartialEq)]
pub struct Drawn {
    /// Another one for each frame, so that a number of an old frame is known.
    serial: i64,
    pub view: View,
    parts: Vec<Part>,
    pub meshes: BTreeMap<u32, Arc<Mesh>>,
}

/// What the vertex shader reads of one part: the rows of its place, and its
/// tint as red, green, blue and alpha.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Instance {
    pub rows: [[f32; 4]; 3],
    pub tint: [u8; 4],
}

/// What the vertex shader reads for a whole frame: a matrix by columns, a way
/// and two colors.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Uniforms {
    pub view: [[f32; 4]; 4],
    pub to_sun: [f32; 4],
    pub sun: [f32; 4],
    pub ambient: [f32; 4],
}

impl View {
    /// For an image of `sides` that is drawn turned.
    pub fn uniforms(&self, turn: Turn, sides: [u32; 2]) -> Uniforms {
        let color = |argb: u32| {
            let [blue, green, red, _] = argb.to_le_bytes();
            [red, green, blue, 255].map(|channel| f32::from(channel) / 255.0)
        };
        let [x, y, z] = self.to_sun;
        Uniforms {
            view: self.camera.matrix(turn, sides),
            to_sun: [x, y, z, 0.0],
            sun: color(self.sun),
            ambient: color(self.ambient),
        }
    }
}

/// The instances of one mesh, drawn by one call.
#[repr(C)]
#[derive(Debug, PartialEq)]
pub struct Run {
    pub mesh: u32,
    pub first: u32,
    pub count: u32,
}

const _: () = {
    assert!(size_of::<Instance>() == 52);
    assert!(size_of::<Uniforms>() == 112);
    assert!(size_of::<Run>() == 12);
};

impl Drawn {
    /// The parts by their mesh. The depth buffer makes the order free.
    pub fn runs(&self) -> (Vec<Instance>, Vec<Run>) {
        let visible = |part: &&Part| part.place.is_finite();
        let mut parts: Vec<_> = self.parts.iter().filter(visible).collect();
        parts.sort_by_key(|part| part.mesh);
        let mut runs: Vec<Run> = Vec::new();
        for (first, part) in (0..).zip(&parts) {
            match runs.last_mut() {
                Some(run) if run.mesh == part.mesh => run.count += 1,
                _ => runs.push(Run {
                    mesh: part.mesh,
                    first,
                    count: 1,
                }),
            }
        }
        let instance = |part: &&Part| {
            let [blue, green, red, alpha] = part.tint.to_le_bytes();
            Instance {
                rows: part.place.0,
                tint: [red, green, blue, alpha],
            }
        };
        (parts.iter().map(instance).collect(), runs)
    }
}

pub struct Scene<'a, S: Screen<Scene = Drawn>> {
    canvas: &'a Canvas<'a, S>,
    /// Whether the renderer is there to draw meshes.
    ready: &'a dyn Fn() -> bool,
    /// Whether it was in this run, also when nobody asked `available`.
    was_ready: &'a dyn Fn() -> bool,
    view: Cell<View>,
    meshes: RefCell<BTreeMap<u32, Arc<Mesh>>>,
    next_mesh: Cell<u32>,
    next_frame: Cell<i64>,
    used: Arc<Used>,
}

fn floats<const N: usize>(args: &[HostValue]) -> Result<[f64; N], &'static str> {
    let mut numbers = [0.0; N];
    if args.len() != N {
        return Err(ARGUMENTS);
    }
    for (number, arg) in numbers.iter_mut().zip(args) {
        let HostValue::Float(value) = arg else {
            return Err(ARGUMENTS);
        };
        *number = *value;
    }
    Ok(numbers)
}

fn color(argb: i64) -> Result<u32, &'static str> {
    let color = argb as u32;
    if color >> 24 == 0xFF {
        Ok(color)
    } else {
        Err(ALPHA)
    }
}

fn done(value: HostValue) -> Call {
    Ok(HostCall::Done(value))
}

impl<'a, S: Screen<Scene = Drawn>> Scene<'a, S> {
    pub fn new(
        canvas: &'a Canvas<'a, S>,
        ready: &'a dyn Fn() -> bool,
        was_ready: &'a dyn Fn() -> bool,
    ) -> Self {
        Self {
            canvas,
            ready,
            was_ready,
            view: Cell::default(),
            meshes: RefCell::default(),
            next_mesh: Cell::default(),
            // So that 0 is never the number of a part.
            next_frame: Cell::new(1),
            used: Arc::default(),
        }
    }

    fn mesh(&self, args: &[HostValue]) -> Call {
        let [HostValue::Bytes(bytes)] = args else {
            return Err(ARGUMENTS);
        };
        let mesh = Mesh::new(bytes, &self.used)?;
        let id = self.next_mesh.get();
        self.next_mesh.set(id.wrapping_add(1));
        self.meshes.borrow_mut().insert(id, Arc::new(mesh));
        done(HostValue::Resource(id.into()))
    }

    /// Forgets a mesh that the program has dropped; a frame that shows it
    /// keeps it.
    pub fn release(&self, id: u64) {
        self.meshes.borrow_mut().remove(&(id as u32));
    }

    fn look(&self, view: View) -> Call {
        self.view.set(view);
        self.canvas.scene(|scene| {
            if let Some(scene) = scene {
                scene.view = view;
            }
        });
        done(HostValue::Void)
    }

    fn camera(&self, args: &[HostValue]) -> Call {
        let [x, y, z, at_x, at_y, at_z, degrees] = floats(args)?;
        if !(1.0..=170.0).contains(&degrees) {
            return Err(DEGREES);
        }
        let eye = [x, y, z].map(|number| number as f32);
        let ahead = unit([at_x - x, at_y - y, at_z - z]).ok_or(CAMERA)?;
        if !eye.iter().all(|number| number.is_finite()) {
            return Err(CAMERA);
        }
        let camera = Camera {
            eye,
            ahead,
            degrees: degrees as f32,
        };
        self.look(View {
            camera,
            ..self.view.get()
        })
    }

    fn light(&self, args: &[HostValue]) -> Call {
        let [way @ .., HostValue::Int(sun), HostValue::Int(ambient)] = args else {
            return Err(ARGUMENTS);
        };
        let way: [f64; 3] = floats(way)?;
        self.look(View {
            to_sun: unit(way.map(|number| -number)).ok_or(LIGHT)?,
            sun: color(*sun)?,
            ambient: color(*ambient)?,
            ..self.view.get()
        })
    }

    fn part(&self, args: &[HostValue]) -> Call {
        let [HostValue::Int(parent), args @ ..] = args else {
            return Err(ARGUMENTS);
        };
        self.add(Some(*parent), args)
    }

    fn add(&self, parent: Option<i64>, args: &[HostValue]) -> Call {
        let [HostValue::Resource(id), place @ .., HostValue::Int(tint)] = args else {
            return Err(ARGUMENTS);
        };
        let [x, y, z, yaw, pitch, roll, size] = floats(place)?;
        if !(self.was_ready)() {
            return Err(NO_3D);
        }
        let tint = color(*tint)?;
        let id = *id as u32;
        let meshes = self.meshes.borrow();
        let mesh = meshes.get(&id).ok_or(ARGUMENTS)?;
        let place = Place::new([x, y, z], [yaw, pitch, roll], size);
        self.canvas.can_draw()?;
        self.canvas.scene(|scene| {
            let place = match parent {
                None => place,
                Some(parent) => scene
                    .as_ref()
                    .filter(|scene| scene.serial == parent >> PART_BITS)
                    .and_then(|scene| scene.parts.get(parent as usize % MAX_PARTS))
                    .ok_or(NO_PARENT)?
                    .place
                    .join(&place),
            };
            let scene = scene.get_or_insert_with(|| Drawn {
                serial: self.next_frame.replace(self.next_frame.get() + 1),
                view: self.view.get(),
                parts: Vec::new(),
                meshes: BTreeMap::new(),
            });
            let number = scene.parts.len();
            if number == MAX_PARTS {
                return Err(TOO_MANY);
            }
            scene.meshes.entry(id).or_insert_with(|| Arc::clone(mesh));
            scene.parts.push(Part {
                mesh: id,
                place,
                tint,
            });
            done(HostValue::Int(scene.serial << PART_BITS | number as i64))
        })
    }

    pub fn calls(&self) -> Calls<'_> {
        Calls([
            Box::new(|_| done(HostValue::Bool((self.was_ready)() && (self.ready)()))),
            Box::new(|args| heap::host_io(|| self.mesh(&args))),
            Box::new(|args| self.camera(&args)),
            Box::new(|args| self.light(&args)),
            Box::new(|args| heap::host_io(|| self.add(None, &args))),
            Box::new(|args| heap::host_io(|| self.part(&args))),
        ])
    }

    /// Runs `body` with the registry of the module; the VM that uses it
    /// lives inside `body`.
    pub fn with_functions<R>(&self, body: impl FnOnce(HostRegistry<'_>) -> R) -> R {
        body(HostRegistry::new(&self.calls().functions()))
    }
}

/// Runs `body` with a `Scene` registry whose calls all fail, for child VMs.
pub fn without_scene<R>(body: impl FnOnce(HostRegistry<'_>) -> R) -> R {
    body(HostRegistry::new(&Calls::without_scene().functions()))
}

/// What the functions of a `Scene` do, as `canvas::Calls`.
pub struct Calls<'a>([Box<Handler<'a>>; 6]);

impl Calls<'_> {
    /// They all fail, for child VMs.
    pub fn without_scene() -> Self {
        Self(std::array::from_fn(|_| {
            Box::new(|_: Vec<HostValue>| Err(NO_SCENE)) as _
        }))
    }

    pub fn functions(&self) -> [HostFunction<'_>; 6] {
        table(self.0.each_ref().map(|call| &**call))
    }
}

fn table<'a>(calls: [&'a Handler<'a>; 6]) -> [HostFunction<'a>; 6] {
    use HostType::{Bool, Bytes, Float, Int, Void};
    const MESH: HostType = HostType::Resource(MESH_RESOURCE);
    let [available, mesh, camera, light, draw, part] = calls;
    let function = |key, params, returns, call| HostFunction {
        key,
        params,
        returns: HostReturn::Value(returns),
        call,
    };
    [
        function("Scene.available", &[], Bool, available),
        function("Scene.mesh", &[Bytes], MESH, mesh),
        function("Scene.camera", &[Float; 7], Void, camera),
        function("Scene.light", &[Float, Float, Float, Int, Int], Void, light),
        function(
            "Scene.draw",
            &[MESH, Float, Float, Float, Float, Float, Float, Float, Int],
            Int,
            draw,
        ),
        function(
            "Scene.part",
            &[
                Int, MESH, Float, Float, Float, Float, Float, Float, Float, Int,
            ],
            Int,
            part,
        ),
    ]
}

#[cfg(test)]
mod tests {
    use HostValue::{Float, Int, Resource};

    use std::sync::atomic::Ordering;

    use super::*;
    use crate::canvas::Other;
    use crate::mesh::tests::bytes;

    type Host<'a> = &'a dyn Fn(&str, Vec<HostValue>) -> Call;

    /// Keeps the last frame, as a screen that shows it.
    #[derive(Default)]
    struct Glass {
        next: RefCell<Option<Arc<Frame>>>,
        last: RefCell<Option<Arc<Frame>>>,
    }

    impl Screen for Glass {
        type Scene = Drawn;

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
            let frame = Arc::new(frame);
            self.last.replace(Some(Arc::clone(&frame)));
            *next = Some(frame);
            None
        }

        fn frame_taken(&self) -> bool {
            self.next.borrow().is_none()
        }

        fn has_event(&self) -> bool {
            false
        }

        fn pop(&self) -> Option<crate::event::Event> {
            None
        }
    }

    fn offered(
        ready: &dyn Fn() -> bool,
        was_ready: &dyn Fn() -> bool,
        body: impl FnOnce(&dyn Fn() -> Arc<Frame>, &Scene<'_, Glass>, Host<'_>),
    ) {
        let glass = Glass::default();
        let clock = micro_hosted::StdClock::new();
        let canvas = Canvas::new(&glass, &clock, None);
        let scene = Scene::new(&canvas, ready, was_ready);
        canvas.with_functions(|shapes| {
            scene.with_functions(|functions| {
                let call = |key: &str, args| {
                    let mut all = shapes.functions().iter().chain(functions.functions());
                    (all.find(|function| function.key == key).unwrap().call)(args)
                };
                let present = || {
                    call("Canvas.present", vec![]).unwrap();
                    let frame = glass.next.take().unwrap();
                    assert!(canvas.over().is_some());
                    frame
                };
                body(&present, &scene, &call);
            });
        });
    }

    fn mesh(call: Host<'_>) -> u64 {
        let made = call("Scene.mesh", vec![HostValue::Bytes(bytes(3, &[0, 1, 2]))]);
        let Ok(HostCall::Done(Resource(mesh))) = made else {
            panic!("no mesh: {made:?}");
        };
        mesh
    }

    /// The arguments of `draw`, for a mesh at `x` with a pitch and a size.
    fn at(mesh: u64, x: f64, pitch: f64, size: f64) -> Vec<HostValue> {
        let numbers = [x, 0.0, 0.0, 0.0, pitch, 0.0, size].map(Float);
        let mut args = vec![Resource(mesh)];
        args.extend(numbers);
        args.push(Int(0xFF10_2030));
        args
    }

    fn on(parent: i64, mut args: Vec<HostValue>) -> Vec<HostValue> {
        args.insert(0, Int(parent));
        args
    }

    /// What `draw` gives for a part of a frame, the first one being 0.
    fn number(frame: i64, part: i64) -> Call {
        done(Int((frame + 1) * 4096 + part))
    }

    #[test]
    fn a_frame_holds_its_parts_by_mesh() {
        offered(&|| true, &|| true, |present, scene, call| {
            let (one, two) = (mesh(call), mesh(call));
            assert_eq!(call("Scene.draw", at(two, 5.0, 90.0, 2.0)), number(0, 0));
            assert_eq!(call("Scene.draw", at(one, 1.0, 0.0, 1.0)), number(0, 1));
            let joined = on(4096, at(two, 1.0, 0.0, 1.0));
            assert_eq!(call("Scene.part", joined), number(0, 2));
            assert_eq!(
                call("Scene.draw", at(one, f64::NAN, 0.0, 1.0)),
                number(0, 3)
            );
            scene.release(1);
            let frame = present();
            let drawn = frame.scene.as_ref().unwrap();
            let (instances, runs) = drawn.runs();
            let run = |mesh, first, count| Run { mesh, first, count };
            assert_eq!(runs, [run(0, 0, 1), run(1, 1, 2)]);
            let places: Vec<_> = instances.iter().map(|part| part.rows[0][3]).collect();
            assert_eq!(places, [1.0, 5.0, 7.0]);
            assert_eq!(instances[0].tint, [0x10, 0x20, 0x30, 0xFF]);
            assert_eq!(drawn.meshes.len(), 2);
            // The next frame starts empty, and `clear` empties one.
            assert_eq!(present().scene, None);
            assert_eq!(call("Scene.draw", at(one, 1.0, 0.0, 1.0)), number(1, 0));
            call("Canvas.clear", vec![Int(0)]).unwrap();
            assert_eq!(present().scene, None);
        });
    }

    #[test]
    fn the_camera_and_the_light_stay() {
        offered(&|| true, &|| true, |present, _, call| {
            let mesh = mesh(call);
            let camera = |x: f64, degrees: f64| {
                let numbers = [x, 0.0, 9.0, 0.0, 0.0, 9.0, degrees];
                call("Scene.camera", numbers.map(Float).into())
            };
            let light = |y: f64| {
                let mut args = Vec::from([0.0, y, 0.0].map(Float));
                args.extend([Int(0xFF00_0001), Int(0xFF00_0002)]);
                call("Scene.light", args)
            };
            assert_eq!(light(0.0), Err(LIGHT));
            assert_eq!(light(-1e20), done(HostValue::Void));
            assert_eq!(light(-2.0), done(HostValue::Void));
            for (x, degrees, want) in [
                (0.0, 60.0, Err(CAMERA)),
                (f64::NAN, 60.0, Err(CAMERA)),
                (1e39, 60.0, Err(CAMERA)),
                (1e20, 60.0, done(HostValue::Void)),
                (1e-30, 60.0, done(HostValue::Void)),
                (4.0, 0.9, Err(DEGREES)),
                (4.0, 170.1, Err(DEGREES)),
                (4.0, f64::NAN, Err(DEGREES)),
                (4.0, 170.0, done(HostValue::Void)),
            ] {
                assert_eq!(camera(x, degrees), want, "{x} {degrees}");
            }
            for _ in 0..2 {
                call("Scene.draw", at(mesh, 0.0, 0.0, 1.0)).unwrap();
                let frame = present();
                let view = frame.scene.as_ref().unwrap().view;
                assert_eq!(view.camera.ahead, [-1.0, 0.0, 0.0]);
                assert_eq!(
                    (view.to_sun[1], view.sun, view.ambient),
                    (1.0, 0xFF00_0001, 0xFF00_0002)
                );
            }
            // Also for a frame that has its meshes already.
            call("Scene.draw", at(mesh, 0.0, 0.0, 1.0)).unwrap();
            camera(-4.0, 60.0).unwrap();
            let frame = present();
            assert_eq!(frame.scene.as_ref().unwrap().view.camera.eye[0], -4.0);
        });
    }

    #[test]
    fn a_part_needs_a_parent_in_the_frame_and_room() {
        offered(&|| true, &|| true, |present, _, call| {
            let mesh = mesh(call);
            let part = |parent| call("Scene.part", on(parent, at(mesh, 0.0, 0.0, 1.0)));
            let draw = || call("Scene.draw", at(mesh, 0.0, 0.0, 1.0));
            assert_eq!(part(0), Err(NO_PARENT));
            for count in 0..MAX_PARTS as i64 {
                assert_eq!(draw(), number(0, count));
            }
            assert_eq!(part(MAX_PARTS as i64), Err(TOO_MANY));
            for none in [-1, 0, 2 * MAX_PARTS as i64] {
                assert_eq!(part(none), Err(NO_PARENT), "{none}");
            }
            present();
            // The number of an old frame joins nothing in a new one.
            let clear = || drop(call("Canvas.clear", vec![Int(0)]).unwrap());
            for empties in [&|| drop(present()), &clear as &dyn Fn()] {
                let Ok(HostCall::Done(Int(old))) = draw() else {
                    panic!("no part");
                };
                assert!(part(old).is_ok());
                empties();
                assert_eq!(part(old), Err(NO_PARENT));
                draw().unwrap();
                assert_eq!(part(old), Err(NO_PARENT));
                clear();
            }
        });
    }

    #[test]
    fn a_color_is_solid() {
        offered(&|| true, &|| true, |_, _, call| {
            let mut args = at(mesh(call), 0.0, 0.0, 1.0);
            args.pop();
            args.push(Int(0x80FF_FFFF));
            assert_eq!(call("Scene.draw", args), Err(ALPHA));
            for colors in [[0, 0xFF00_0000], [0xFF00_0000, 0]] {
                let mut args = Vec::from([0.0, -1.0, 0.0].map(Float));
                args.extend(colors.map(Int));
                assert_eq!(call("Scene.light", args), Err(ALPHA));
            }
        });
    }

    /// With no `Canvas.clear` a frame has no words, only its meshes.
    #[test]
    fn a_frame_of_meshes_alone_takes_the_place_of_the_one_before() {
        offered(&|| true, &|| true, |present, scene, call| {
            call("Canvas.clear", vec![Int(0)]).unwrap();
            for has_words in [true, false, false] {
                let mesh = mesh(call);
                call("Scene.draw", at(mesh, 0.0, 0.0, 1.0)).unwrap();
                scene.release(mesh);
                let frame = present();
                assert!(frame.scene.is_some());
                assert_eq!(!frame.words.is_empty(), has_words);
                // The one before is on no screen, so its mesh is gone.
                assert_eq!(scene.used.meshes.load(Ordering::Relaxed), 1);
            }
        });
    }

    /// The program gives a mesh up while the frame on the screen holds it, so
    /// the last holder goes away inside a call of the host.
    #[test]
    fn a_mesh_gives_the_heap_of_the_program_back() {
        offered(&|| true, &|| true, |present, scene, call| {
            let _limit = heap::RunLimit::thread(std::num::NonZeroUsize::new(1 << 20));
            let big = heap::host_io(|| bytes(3000, &[0, 1, 2]));
            let mut left = Vec::with_capacity(4);
            for _ in 0..4 {
                let made = call("Scene.mesh", vec![HostValue::Bytes(big.clone())]);
                let Ok(HostCall::Done(Resource(mesh))) = made else {
                    panic!("no mesh: {made:?}");
                };
                call("Scene.draw", at(mesh, 0.0, 0.0, 1.0)).unwrap();
                heap::host_io(present);
                scene.release(mesh);
                left.push(heap::available());
            }
            assert_eq!(left[1..], [left[0]; 3]);
            assert!(left[0] > (1 << 20) - 1000, "{left:?}");
        });
    }

    #[test]
    fn child_vms_have_no_scene() {
        without_scene(|registry| {
            for function in registry.functions() {
                assert_eq!((function.call)(vec![]), Err(NO_SCENE), "{}", function.key);
            }
        });
    }

    #[test]
    fn a_tree_takes_no_mesh() {
        offered(&|| true, &|| true, |_, scene, call| {
            let mesh = mesh(call);
            let tree = Other {
                shape: "a tree",
                present: None,
            };
            scene.canvas.start_other(tree, &[]).unwrap();
            assert_eq!(call("Scene.draw", at(mesh, 0.0, 0.0, 1.0)), Err("a tree"));
        });
    }

    #[test]
    fn a_draw_fails_only_in_a_run_that_never_had_vulkan() {
        // The third: the renderer is on, but its answer came too late.
        for (is, was) in [(false, false), (true, true), (true, false), (false, true)] {
            offered(&|| is, &|| was, |_, _, call| {
                let mesh = mesh(call);
                let draw = || call("Scene.draw", at(mesh, 0.0, 0.0, 1.0));
                assert_eq!(draw(), if was { number(0, 0) } else { Err(NO_3D) });
                assert_eq!(
                    call("Scene.available", vec![]),
                    done(HostValue::Bool(is && was))
                );
                if was {
                    let unknown = call("Scene.draw", at(9, 0.0, 0.0, 1.0));
                    assert_eq!(unknown, Err(ARGUMENTS));
                }
            });
        }
    }
}
