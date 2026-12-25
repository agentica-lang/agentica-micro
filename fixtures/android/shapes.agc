# Meshes for the `Scene` fixtures, in the format of `Scene.mesh`.
import {Canvas} from "../../boards/android/canvas"
import {AndroidCanvas as Android} from "pkg/canvas-android/canvas"

struct Point
  x: Float
  y: Float
  z: Float
end

# Turns Vulkan on. A run may start before its window is there, so a `false` is
# the answer only once some frames went by.
def vulkan() -> Bool
  for _ in 1..60
    return true if Android.vulkan(true)
    Canvas.clear(0xFF000000)
    Canvas.present()
  end
  false
end

# A box of the given sides. Its 0, 0, 0 is in the middle of it, `drop` below
# its top: 0.0 puts it on the top, where an arm hangs from.
def box(w: Float, h: Float, d: Float, drop: Float, color: List[Int]) -> Bytes
  sides = [
    [0, 0, 1, 1, 0, 0, 0, 1, 0],
    [0, 0, -1, -1, 0, 0, 0, 1, 0],
    [1, 0, 0, 0, 0, -1, 0, 1, 0],
    [-1, 0, 0, 0, 0, 1, 0, 1, 0],
    [0, 1, 0, 1, 0, 0, 0, 0, -1],
    [0, -1, 0, 1, 0, 0, 0, 0, 1],
  ]
  corners = [[-1, -1], [1, -1], [1, 1], [-1, 1]]
  vertices = sides.flat_map do |side|
    corners.map do |corner|
      at = [0, 1, 2].map do |axis|
        (side[axis] + side[axis + 3] * corner[0] + side[axis + 6] * corner[1]).to_f / 2.0
      end
      place = Point(x: at[0] * w, y: (at[1] - 0.5) * h + drop, z: at[2] * d)
      vertex(place, Point(x: side[0].to_f, y: side[1].to_f, z: side[2].to_f), color)
    end
  end
  indexes = (0..5).to_a.flat_map do |side|
    [0, 1, 2, 0, 2, 3].map(->(corner) { side * 4 + corner })
  end
  whole(vertices, indexes)
end

# A ball of radius 1 with `rings` times 4 * `rings` triangles.
def ball(rings: Int, color: List[Int]) -> Bytes
  columns = rings * 2
  vertices = (0..rings).to_a.flat_map do |ring|
    down = 3.14159265 * ring.to_f / rings.to_f
    (0..columns).to_a.map do |column|
      round = 6.2831853 * column.to_f / columns.to_f
      at = Point(x: Math.sin(down) * Math.sin(round), y: Math.cos(down), z: Math.sin(down) * Math.cos(round))
      vertex(at, at, color)
    end
  end
  indexes = (0..rings - 1).to_a.flat_map do |ring|
    (0..columns - 1).to_a.flat_map do |column|
      a = ring * (columns + 1) + column
      b = a + columns + 1
      [a, b, b + 1, a, b + 1, a + 1]
    end
  end
  whole(vertices, indexes)
end

private

def vertex(at: Point, normal: Point, color: List[Int]) -> Bytes
  numbers = [at.x, at.y, at.z, normal.x, normal.y, normal.z]
  words(numbers.map(->(number) { float_bits(number) }), 4) + Bytes.from_list(color.push(255)).unwrap!
end

def whole(vertices: List[Bytes], indexes: List[Int]) -> Bytes
  words([vertices.length, indexes.length], 4) + Bytes.concat(vertices) + words(indexes, 2)
end

# The numbers in little endian, each of so many bytes.
def words(numbers: List[Int], size: Int) -> Bytes
  bytes = numbers.flat_map do |number|
    (0..size - 1).to_a.map(->(byte) { number.shift_right(8 * byte).bit_and(0xFF) })
  end
  Bytes.from_list(bytes).unwrap!
end

# The bits of a number as a 32-bit float, which has 29 bits less of fraction
# than a Float and another zero for its exponent.
def float_bits(number: Float) -> Int
  return 0 if number.abs < 0.000001
  bits = number.abs.to_bits.to_i.unwrap!
  exponent = bits.shift_right(52) - 1023 + 127
  sign = number.to_bits.shift_right(63).to_i.unwrap!
  sign.shift_left(31) + exponent.shift_left(23) + bits.shift_right(29).bit_and(0x7FFFFF)
end
