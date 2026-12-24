# Each call of `Scene`, in a run with no Vulkan: `draw` ends it.
import {Canvas} from "../../boards/android/canvas"
import {Scene} from "../../boards/android/scene"

WHITE = 0xFFFFFFFF

def main() -> Void
  mesh = Scene.mesh(triangle())
  Scene.camera(0.0, 2.0, 6.0, 0.0, 0.0, 0.0, 60.0)
  Scene.light(0.0, -1.0, -1.0, WHITE, 0xFF404040)
  puts("available #{Scene.available()}")
  Canvas.clear(0xFF203040)
  body = Scene.draw(mesh, 0.0, 0.0, 0.0, 30.0, 0.0, 0.0, 1.0, WHITE)
  _ = Scene.part(body, mesh, 1.0, 0.0, 0.0, 0.0, 45.0, 0.0, 0.5, WHITE)
  Canvas.present()
end

# 1.0 as a 32-bit float ends in the bytes 128 and 63; the others are 0.
def triangle() -> Bytes
  normal_and_color = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 128, 63, 255, 128, 0, 255]
  vertices = [[0, 0, 0, 0], [128, 63, 0, 0], [0, 0, 128, 63]].flat_map do |at|
    [0, 0, at[0], at[1], 0, 0, at[2], at[3], 0, 0, 0, 0] + normal_and_color
  end
  Bytes.from_list([3, 0, 0, 0, 3, 0, 0, 0] + vertices + [0, 0, 1, 0, 2, 0]).unwrap!
end
