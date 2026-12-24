//! The arithmetic of `Scene`: where a mesh is in the world. The axes and the
//! order of the turns are in `boards/android/scene.agc`.

pub(crate) type Vector = [f32; 3];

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
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Camera {
    pub(crate) eye: Vector,
    /// The way it looks, of length 1.
    pub(crate) ahead: Vector,
    pub(crate) degrees: f32,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dot(a: Vector, b: Vector) -> f32 {
        a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
    }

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
}
