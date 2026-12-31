//! The meshes of `Scene`: checked bytes, in the format that
//! `boards/android/scene.agc` gives, held by the program and by the frames
//! that show them.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

/// The two counts.
const HEADER: usize = 8;
/// Two vectors and a color.
pub(crate) const VERTEX: usize = 28;
const INDEX: usize = 2;

const MAX_VERTICES: usize = 1 << 16;
const MAX_INDEXES: usize = 3 << 16;
/// Of all the meshes that live, as `Image` counts its own.
const MAX_MESHES: usize = 256;
const MAX_BYTES: usize = 16 * 1024 * 1024;

const COUNTS: &str = "a mesh needs 3 to 65536 vertices and 3 to 196608 indexes, 3 a triangle";
const LENGTH: &str = "the bytes of a mesh do not have the length that its counts give";
const NOT_FINITE: &str = "a number of a mesh is not finite";
const NO_NORMAL: &str = "a normal of a mesh has no length";
const UNUSED: &str = "the byte after the color of a vertex is 255";
const NO_VERTEX: &str = "an index of a mesh is past its last vertex";
const TOO_MANY: &str = "the meshes are more than 256 or take more than 16 MiB";

static NEXT_TOKEN: AtomicU64 = AtomicU64::new(0);

/// The meshes that live, and their bytes.
#[derive(Debug, Default)]
pub struct Used {
    pub(crate) meshes: AtomicUsize,
    bytes: AtomicUsize,
}

#[derive(Debug)]
pub struct Mesh {
    bytes: Vec<u8>,
    vertices: usize,
    indexes: usize,
    token: u64,
    used: Arc<Used>,
}

impl Mesh {
    pub fn new(bytes: &[u8], used: &Arc<Used>) -> Result<Self, &'static str> {
        let [vertices, indexes, ..] = bytes.as_chunks().0 else {
            return Err(LENGTH);
        };
        let [vertices, indexes] =
            [vertices, indexes].map(|count| u32::from_le_bytes(*count) as usize);
        if !(3..=MAX_VERTICES).contains(&vertices)
            || !(3..=MAX_INDEXES).contains(&indexes)
            || !indexes.is_multiple_of(3)
        {
            return Err(COUNTS);
        }
        let split = HEADER + vertices * VERTEX;
        if bytes.len() != split + indexes * INDEX {
            return Err(LENGTH);
        }
        if used.meshes.load(Ordering::Relaxed) >= MAX_MESHES
            || used.bytes.load(Ordering::Relaxed) + bytes.len() > MAX_BYTES
        {
            return Err(TOO_MANY);
        }
        let past = |index: &[u8; INDEX]| usize::from(u16::from_le_bytes(*index)) >= vertices;
        if bytes[split..].as_chunks().0.iter().any(past) {
            return Err(NO_VERTEX);
        }
        // Checked and changed in a copy, which is not of the program's heap.
        let mut bytes = bytes.to_vec();
        for vertex in bytes[HEADER..split].as_chunks_mut::<VERTEX>().0 {
            let [x, y, z, normal @ .., [_, _, _, unused]] = vertex.as_chunks_mut().0 else {
                return Err(LENGTH);
            };
            let number = |bytes: &[u8; 4]| f32::from_le_bytes(*bytes);
            let finite = |bytes: &[u8; 4]| number(bytes).is_finite();
            if ![*x, *y, *z].iter().chain(&*normal).all(finite) {
                return Err(NOT_FINITE);
            }
            if *unused != 255 {
                return Err(UNUSED);
            }
            let square = |bytes| f64::from(number(bytes)).powi(2);
            let length = normal.iter().map(square).sum::<f64>().sqrt();
            if length == 0.0 {
                return Err(NO_NORMAL);
            }
            for part in normal {
                *part = ((f64::from(number(part)) / length) as f32).to_le_bytes();
            }
        }
        used.meshes.fetch_add(1, Ordering::Relaxed);
        used.bytes.fetch_add(bytes.len(), Ordering::Relaxed);
        Ok(Self {
            bytes,
            vertices,
            indexes,
            token: NEXT_TOKEN.fetch_add(1, Ordering::Relaxed),
            used: Arc::clone(used),
        })
    }
}

/// What the renderer reads.
#[cfg_attr(not(any(target_os = "android", target_os = "ios")), allow(dead_code))]
impl Mesh {
    /// The vertices, and the indexes after them.
    pub fn data(&self) -> &[u8] {
        &self.bytes[HEADER..]
    }

    /// Where the indexes start in `data`.
    pub fn index_start(&self) -> usize {
        self.vertices * VERTEX
    }

    pub fn indexes(&self) -> usize {
        self.indexes
    }

    /// Never given to another mesh, as `Image::token`.
    pub fn token(&self) -> u64 {
        self.token
    }
}

impl PartialEq for Mesh {
    fn eq(&self, other: &Self) -> bool {
        self.bytes == other.bytes
    }
}

impl Drop for Mesh {
    fn drop(&mut self) {
        self.used.meshes.fetch_sub(1, Ordering::Relaxed);
        self.used
            .bytes
            .fetch_sub(self.bytes.len(), Ordering::Relaxed);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Triangles of vertices whose normals all go to +z.
    pub(crate) fn bytes(vertices: u32, indexes: &[u16]) -> Vec<u8> {
        let mut bytes = Vec::from(vertices.to_le_bytes());
        bytes.extend((indexes.len() as u32).to_le_bytes());
        for vertex in 0..vertices {
            let numbers = [vertex as f32, 0.0, 0.0, 0.0, 0.0, 1.0];
            bytes.extend(numbers.iter().flat_map(|number| number.to_le_bytes()));
            bytes.extend([255, 128, 0, 255]);
        }
        bytes.extend(indexes.iter().flat_map(|index| index.to_le_bytes()));
        bytes
    }

    fn with(at: usize, value: [u8; 4]) -> Vec<u8> {
        let mut bytes = bytes(3, &[0, 1, 2]);
        bytes[at..at + 4].copy_from_slice(&value);
        bytes
    }

    #[test]
    fn the_bytes_are_checked() {
        let good = || bytes(3, &[0, 1, 2]);
        let cut = |len: usize| good()[..len].to_vec();
        let mut longer = good();
        longer.push(0);
        let rows = [
            ("whole", good(), None),
            ("the most vertices", bytes(65_536, &[0, 1, 65_535]), None),
            ("the most indexes", bytes(3, &[0; 196_608]), None),
            ("empty", vec![], Some(LENGTH)),
            ("half a header", cut(7), Some(LENGTH)),
            ("only a header", cut(8), Some(LENGTH)),
            ("cut", cut(good().len() - 1), Some(LENGTH)),
            ("longer", longer, Some(LENGTH)),
            (
                "a count of vertices that lies",
                with(0, 4u32.to_le_bytes()),
                Some(LENGTH),
            ),
            ("a huge count of vertices", with(0, [255; 4]), Some(COUNTS)),
            ("a huge count of indexes", with(4, [255; 4]), Some(COUNTS)),
            ("two vertices", bytes(2, &[0, 1, 1]), Some(COUNTS)),
            ("too many vertices", bytes(65_537, &[0, 1, 2]), Some(COUNTS)),
            ("too many indexes", bytes(3, &[0; 196_611]), Some(COUNTS)),
            ("no triangle", bytes(3, &[]), Some(COUNTS)),
            ("half a triangle", bytes(3, &[0, 1, 2, 0]), Some(COUNTS)),
            (
                "a place that is no number",
                with(8, f32::NAN.to_le_bytes()),
                Some(NOT_FINITE),
            ),
            (
                "an endless normal",
                with(28, f32::INFINITY.to_le_bytes()),
                Some(NOT_FINITE),
            ),
            ("no normal", with(28, [0; 4]), Some(NO_NORMAL)),
            ("a used byte", with(32, [255, 128, 0, 254]), Some(UNUSED)),
            (
                "a vertex that is not there",
                bytes(3, &[0, 1, 3]),
                Some(NO_VERTEX),
            ),
        ];
        let used = Arc::default();
        for (name, bytes, want) in rows {
            assert_eq!(Mesh::new(&bytes, &used).err(), want, "{name}");
        }
        assert_eq!(used.meshes.load(Ordering::Relaxed), 0);
        assert_eq!(used.bytes.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn normals_get_a_length_of_one() {
        for (z, length) in [(1.0_f32, 1.0), (-1e30, -1.0), (1e-40, 1.0)] {
            let mesh = Mesh::new(&with(28, z.to_le_bytes()), &Arc::default()).unwrap();
            let normal = mesh.bytes[HEADER..].as_chunks::<4>().0[5];
            assert_eq!(f32::from_le_bytes(normal), length, "{z}");
        }
    }

    #[test]
    fn the_meshes_that_live_have_a_limit() {
        let used = Arc::default();
        let small = || Mesh::new(&bytes(3, &[0, 1, 2]), &used);
        let mut held: Vec<_> = (0..MAX_MESHES).map(|_| small().unwrap()).collect();
        assert_eq!(small().err(), Some(TOO_MANY));
        held.pop();
        assert!(small().is_ok());
        held.clear();
        let big = bytes(65_536, &[0, 1, 2]);
        let fits = MAX_BYTES / big.len();
        let held: Vec<_> = (0..fits).map(|_| Mesh::new(&big, &used).unwrap()).collect();
        assert_eq!(Mesh::new(&big, &used).err(), Some(TOO_MANY));
        drop(held);
        assert!(Mesh::new(&big, &used).is_ok());
    }
}
