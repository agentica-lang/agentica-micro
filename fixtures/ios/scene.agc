# Lit cubes that hide each other, a part joined to one, and a shape of Canvas
# over them, for the check in the simulator. It asks for Vulkan first, as on
# Android. It draws until the app is closed, and says so about each second.
import {AndroidCanvas, Canvas} from "../../boards/android/canvas"
import {Scene} from "../../boards/android/scene"

def main() -> Void
  return if not AndroidCanvas.vulkan(true)
  cube = Scene.mesh(cube())
  Scene.camera(0.0, 6.0, 11.0, 0.0, 1.0, 0.0, 60.0)
  Scene.light(-1.0, -2.0, -1.5, 0xFFC0C0B0, 0xFF505060)
  frames = 0
  while true
    Canvas.clear(0xFF203040)
    # The floor, whose top is at 0.0. Each of the others hides a part of the next.
    Scene.draw(cube, 0.0, -5.0, 0.0, 0.0, 0.0, 0.0, 5.0, 0xFF5AA05A)
    Scene.draw(cube, 0.8, 0.5, 3.0, 20.0, 0.0, 0.0, 0.5, 0xFFF0C030)
    body = Scene.draw(cube, 0.0, 1.2, 0.0, 30.0, 0.0, 0.0, 1.2, 0xFF4070E0)
    _ = Scene.part(body, cube, 0.0, 1.5, 0.0, 45.0, 0.0, 0.0, 0.5, 0xFFE05040)
    Canvas.rect(40.0, 100.0, 120.0, 60.0, 12.0, 0x80FFFFFF)
    Canvas.present()
    frames = frames + 1
    if frames % 60 == 0
      puts("shown")
    end
  end
end

# White, with corners at 1.0 and -1.0 of each axis.
def cube() -> Bytes
  sides = [
    [0, 0, 1, 1, 0, 0, 0, 1, 0],
    [0, 0, -1, -1, 0, 0, 0, 1, 0],
    [1, 0, 0, 0, 0, -1, 0, 1, 0],
    [-1, 0, 0, 0, 0, 1, 0, 1, 0],
    [0, 1, 0, 1, 0, 0, 0, 0, -1],
    [0, -1, 0, 1, 0, 0, 0, 0, 1],
  ]
  vertices = sides.flat_map do |side|
    [[-1, -1], [1, -1], [1, 1], [-1, 1]].flat_map do |corner|
      at = [0, 1, 2].map(->(axis) { side[axis] + side[axis + 3] * corner[0] + side[axis + 6] * corner[1] })
      at.concat(side.take(3)).flat_map(&float).concat([255, 255, 255, 255])
    end
  end
  indexes = (0..5).to_a.flat_map do |side|
    [0, 1, 2, 0, 2, 3].flat_map(->(corner) { [side * 4 + corner, 0] })
  end
  Bytes.from_list([24, 0, 0, 0, 36, 0, 0, 0].concat(vertices).concat(indexes)).unwrap!
end

# The bytes of -1.0, 0.0 or 1.0 as a 32-bit float.
def float(number: Int) -> List[Int]
  return [0, 0, 0, 0] if number == 0
  [0, 0, 128, 127 - 64 * number]
end
