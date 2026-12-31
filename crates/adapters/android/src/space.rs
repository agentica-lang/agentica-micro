//! The arithmetic of `Scene`: where a mesh is in the world, and where the
//! world is on the screen. The axes and the order of the turns are in
//! `boards/android/scene.agc`.

#[cfg_attr(
    not(any(target_os = "android", target_os = "ios")),
    allow(unused_imports)
)]
use crate::gpu::Turn;

pub(crate) type Vector = [f32; 3];

/// What a camera sees; `scene.agc` has the same numbers.
#[cfg_attr(not(any(target_os = "android", target_os = "ios")), allow(dead_code))]
const NEAR: f32 = 0.1;
#[cfg_attr(not(any(target_os = "android", target_os = "ios")), allow(dead_code))]
const FAR: f32 = 1000.0;

fn dot(a: Vector, b: Vector) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[cfg_attr(not(any(target_os = "android", target_os = "ios")), allow(dead_code))]
fn cross(a: Vector, b: Vector) -> Vector {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// The way of `a`, whatever its length; `None` when it has none or is not
/// finite.
pub(crate) fn unit(a: [f64; 3]) -> Option<Vector> {
    let most = a.iter().fold(0.0, |most: f64, x| most.max(x.abs()));
    let a = a.map(|x| x / most);
    let length = a.iter().map(|x| x * x).sum::<f64>().sqrt();
    (length.is_normal()).then(|| a.map(|x| (x / length) as f32))
}

/// A turn, a size and a place, as the three rows of a matrix.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Place(pub(crate) [[f32; 4]; 3]);

impl Place {
    /// `turns` are the yaw, the pitch and the roll, in degrees.
    pub(crate) fn new(at: [f64; 3], turns: [f64; 3], size: f64) -> Self {
        let [(sy, cy), (sx, cx), (sz, cz)] = turns.map(|turn| turn.to_radians().sin_cos());
        let size = size.max(0.0);
        let row = |a: f64, b: f64, c: f64, at: f64| {
            [a * size, b * size, c * size, at].map(|number| number as f32)
        };
        Self([
            row(
                cy * cz + sy * sx * sz,
                sy * sx * cz - cy * sz,
                sy * cx,
                at[0],
            ),
            row(cx * sz, cx * cz, -sx, at[1]),
            row(
                cy * sx * sz - sy * cz,
                sy * sz + cy * sx * cz,
                cy * cx,
                at[2],
            ),
        ])
    }

    /// Where `part`, a place in the space of this one, is in the world.
    pub(crate) fn join(&self, part: &Self) -> Self {
        Self(self.0.map(|[a, b, c, at]| {
            let [x, y, z] = &part.0;
            let mut row = std::array::from_fn(|i| a * x[i] + b * y[i] + c * z[i]);
            row[3] += at;
            row
        }))
    }

    #[cfg_attr(not(any(target_os = "android", target_os = "ios")), allow(dead_code))]
    pub(crate) fn is_finite(&self) -> bool {
        self.0
            .as_flattened()
            .iter()
            .all(|number| number.is_finite())
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Camera {
    pub(crate) eye: Vector,
    /// The way it looks, of length 1.
    pub(crate) ahead: Vector,
    pub(crate) degrees: f32,
}

#[cfg_attr(not(any(target_os = "android", target_os = "ios")), allow(dead_code))]
impl Camera {
    /// The matrix, by columns, from the world to the clip space of Vulkan (y
    /// goes down, z from 0 to 1) in an image of `sides` that is drawn turned.
    pub(crate) fn matrix(&self, turn: Turn, sides: [u32; 2]) -> [[f32; 4]; 4] {
        let ahead = self.ahead;
        let top = if ahead[1].abs() < 0.9999 {
            [0.0, 1.0, 0.0]
        } else {
            [0.0, 0.0, ahead[1].signum()]
        };
        let right = unit(cross(ahead, top).map(f64::from)).unwrap_or([1.0, 0.0, 0.0]);
        let up = cross(right, ahead);
        let [width, height] = turn.image(sides);
        let scale = 1.0 / (self.degrees.to_radians() / 2.0).tan();
        let depth = FAR / (FAR - NEAR);
        let (x, y) = (scale * height as f32 / width as f32, -scale);
        let column = |right: f32, up: f32, ahead: f32, near: f32| {
            let [across, down] = turn.place([x * right, y * up]);
            [across, down, depth * (ahead - near), ahead]
        };
        let eye = self.eye.map(|x| -x);
        [
            column(right[0], up[0], ahead[0], 0.0),
            column(right[1], up[1], ahead[1], 0.0),
            column(right[2], up[2], ahead[2], 0.0),
            column(dot(right, eye), dot(up, eye), dot(ahead, eye), NEAR),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moved(place: &Place, [x, y, z]: Vector) -> Vector {
        place
            .0
            .map(|row| dot([row[0], row[1], row[2]], [x, y, z]) + row[3])
    }

    fn near(a: &[f32], b: &[f32]) -> bool {
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-4)
    }

    #[test]
    fn a_turn_goes_the_way_scene_agc_says() {
        let front = [0.0, 0.0, 1.0];
        let side = [1.0, 0.0, 0.0];
        for (turns, from, to) in [
            ([90.0, 0.0, 0.0], front, [1.0, 0.0, 0.0]),
            ([0.0, 90.0, 0.0], front, [0.0, -1.0, 0.0]),
            ([0.0, 0.0, 90.0], side, [0.0, 1.0, 0.0]),
            // The pitch is done before the yaw, and the roll before both.
            ([90.0, 90.0, 0.0], front, [0.0, -1.0, 0.0]),
            ([90.0, 90.0, 90.0], side, [1.0, 0.0, 0.0]),
        ] {
            let got = moved(&Place::new([0.0; 3], turns, 1.0), from);
            assert!(near(&got, &to), "{turns:?} {from:?}: {got:?}");
        }
        let place = Place::new([1.0, 2.0, 3.0], [90.0, 0.0, 0.0], 2.0);
        assert!(near(&moved(&place, front), &[3.0, 2.0, 3.0]));
    }

    #[test]
    fn a_way_has_any_length_but_none() {
        for (y, want) in [
            (-2.0, Some(-1.0)),
            (-1e20, Some(-1.0)),
            (1e-30, Some(1.0)),
            (1e300, Some(1.0)),
            (0.0, None),
            (f64::NAN, None),
            (f64::INFINITY, None),
        ] {
            assert_eq!(unit([0.0, y, 0.0]), want.map(|y| [0.0, y, 0.0]), "{y}");
        }
    }

    #[test]
    fn a_size_of_nothing_hides_the_parts_too() {
        let part = Place::new([1.0, 0.0, 0.0], [30.0, 0.0, 0.0], 1.0);
        for size in [0.0, -1.0, f64::NAN] {
            let parent = Place::new([5.0, 6.0, 7.0], [10.0, 20.0, 30.0], size);
            for place in [parent, parent.join(&part)] {
                assert_eq!(place.0.map(|row| [row[0], row[1], row[2]]), [[0.0; 3]; 3]);
                assert_eq!(place.0.map(|row| row[3]), [5.0, 6.0, 7.0], "{size}");
            }
        }
    }

    #[test]
    fn a_part_moves_with_its_parent() {
        let body = Place::new([10.0, 0.0, 0.0], [90.0, 0.0, 0.0], 2.0);
        let arm = Place::new([1.0, 3.0, 0.0], [0.0, 90.0, 0.0], 0.5);
        let hand = [0.0, 0.0, 1.0];
        let got = moved(&body.join(&arm), hand);
        assert!(near(&got, &moved(&body, moved(&arm, hand))), "{got:?}");
        assert!(near(&got, &[10.0, 5.0, -2.0]), "{got:?}");
    }

    /// Where a point of the world falls: across, down and the depth.
    fn seen(camera: &Camera, turn: Turn, sides: [u32; 2], [x, y, z]: Vector) -> Vector {
        let m = camera.matrix(turn, sides);
        let clip: [f32; 4] =
            std::array::from_fn(|i| m[0][i] * x + m[1][i] * y + m[2][i] * z + m[3][i]);
        [clip[0], clip[1], clip[2]].map(|x| x / clip[3])
    }

    #[test]
    fn the_camera_sees_y_up_and_the_near_before_the_far() {
        let camera = Camera {
            eye: [0.0, 0.0, 10.0],
            ahead: [0.0, 0.0, -1.0],
            degrees: 90.0,
        };
        let sides = [100, 200];
        let see = |at| seen(&camera, Turn::None, sides, at);
        assert!(near(&see([0.0, 0.0, 0.0])[..2], &[0.0, 0.0]));
        // 10 away, 90 degrees see 10 up, and half as much across.
        assert!(near(&see([5.0, 10.0, 0.0])[..2], &[1.0, -1.0]));
        assert!(near(&see([0.0, 0.0, 10.0 - NEAR])[2..], &[0.0]));
        assert!(near(&see([0.0, 0.0, 10.0 - FAR])[2..], &[1.0]));
        assert!(see([0.0, 0.0, 1.0])[2] < see([0.0, 0.0, 0.0])[2]);
        // On a turned screen the image has the sides of the panel.
        let turned = seen(&camera, Turn::Quarter, [200, 100], [5.0, 10.0, 0.0]);
        assert!(near(&turned[..2], &Turn::Quarter.place([1.0, -1.0])));
    }

    #[test]
    fn a_camera_that_looks_straight_down_has_a_top() {
        let camera = Camera {
            eye: [0.0, 10.0, 0.0],
            ahead: [0.0, -1.0, 0.0],
            degrees: 90.0,
        };
        let got = seen(&camera, Turn::None, [100, 100], [5.0, 0.0, -10.0]);
        assert!(near(&got[..2], &[0.5, -1.0]), "{got:?}");
    }
}
