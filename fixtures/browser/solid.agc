# Still frames with meshes, for `solid.py`, which asks for each one with a letter
# and looks at it.
import {Canvas, Event} from "../../boards/android/canvas"
import {Scene} from "../../boards/android/scene"
import {AndroidCanvas as Android} from "pkg/canvas-android/canvas"
import Other from "../ios/scene"

WHITE = 0xFFFFFFFF
SKY = 0xFF203040
# Of the sides of a cube: +z, -z, +x, -x, +y and -y.
PAINT = [
  [255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 0], [255, 0, 255], [0, 255, 255],
]

struct Meshes
  white: Scene.Mesh
  painted: Scene.Mesh
  sheet: Scene.Mesh
end

def main() -> Void
  white = Scene.mesh(Other.cube())
  puts("off #{Android.vulkan(false)}, parts #{parts(white, 1)}")
  puts("asked #{Scene.available()} #{Android.vulkan(true)} #{Scene.available()}")
  meshes = Meshes(white: white, painted: Scene.mesh(painted()), sheet: Scene.mesh(sheet()))
  Scene.camera(0.0, 0.0, 30.0, 0.0, 0.0, 0.0, 20.0)
  Scene.light(0.0, 0.0, -2.0, 0xFF808080, 0xFF404040)
  flat()
  while true
    Canvas.wait(60000)
    case Canvas.event()
      Event.Text("s") -> Other.main()
      Event.Text(letter) ->
        case letter
          "f" -> flat()
          "o" -> puts("off #{Android.vulkan(false)} #{Scene.available()}")
          "i" -> puts("on #{Android.vulkan(true)} #{Scene.available()}")
          "n" -> many()
          "l" -> limits(white)
          _ -> draw(meshes)
        end
        puts("done #{letter}")
      _ -> nil
    end
  end
end

def draw(meshes: Meshes) -> Void
  white = meshes.white
  painted = meshes.painted
  Canvas.clear(SKY)
  # Each side of the cube in its turn.
  turns = [[0, 0], [180, 0], [-90, 0], [90, 0], [0, 90], [0, -90]]
  turns.each_with_index do |turn, i|
    x = i.to_f * 2.2 - 5.5
    Scene.draw(painted, x, 3.0, 0.0, turn[0].to_f, turn[1].to_f, 0.0, 0.8, WHITE)
  end
  # A small one before a large one, drawn first and then last.
  Scene.draw(white, -5.0, 0.0, 3.0, 0.0, 0.0, 0.0, 0.4, 0xFFFF0000)
  Scene.draw(white, -5.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.8, 0xFF0000FF)
  Scene.draw(painted, -2.0, 0.0, 0.0, 180.0, 0.0, 0.0, 0.8, WHITE)
  Scene.draw(painted, -2.0, 0.0, 3.0, 0.0, 0.0, 0.0, 0.4, WHITE)
  # The part goes 4.0 to the right, as its parent has turned and is larger.
  body = Scene.draw(white, 1.0, 0.0, 0.0, 90.0, 0.0, 0.0, 0.8, 0xFF80FF00)
  _ = Scene.part(body, painted, 0.0, 0.0, 5.0, 0.0, 0.0, 0.0, 0.5, 0xFF8000FF)
  Scene.draw(white, 0.0, -3.0, 0.0, 0.0, 0.0, 0.0, 0.8, WHITE)
  # The second one shows its back, which is not drawn.
  Scene.draw(meshes.sheet, -5.0, -3.0, 0.0, 0.0, 0.0, 0.0, 0.8, WHITE)
  Scene.draw(meshes.sheet, -2.5, -3.0, 0.0, 180.0, 0.0, 0.0, 0.8, WHITE)
  Canvas.rect(200.0, 200.0, 50.0, 80.0, 0.0, 0x80000000)
  Canvas.rect(210.0, 245.0, 30.0, 10.0, 0.0, 0xFF00FF00)
  Canvas.present()
end

def flat() -> Void
  Canvas.clear(SKY)
  Canvas.rect(200.0, 200.0, 50.0, 80.0, 0.0, 0xFFFFFFFF)
  Canvas.present()
end

# More than may live at a time, each one shown and dropped.
def many() -> Void
  data = Other.cube()
  for _ in 1..300
    Canvas.clear(SKY)
    Scene.draw(Scene.mesh(data), 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, WHITE)
    Canvas.present()
  end
end

# Three live already.
def limits(mesh: Scene.Mesh) -> Void
  puts("meshes #{more(253)}")
  puts("meshes #{more(254)}")
  Canvas.clear(SKY)
  puts("parts #{parts(mesh, 4096)}")
  Canvas.clear(SKY)
  puts("parts #{parts(mesh, 4097)}")
  Canvas.clear(SKY)
end

def more(count: Int) -> String
  data = Other.cube()
  told(Task.spawn do ok((1..count).to_a.map(->(_) { Scene.mesh(data) }).length) end)
end

def parts(mesh: Scene.Mesh, count: Int) -> String
  told(Task.spawn do
    for _ in 1..count
      Scene.draw(mesh, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.1, WHITE)
    end
    ok(count)
  end)
end

# A refusal ends the task.
def told(task: Task[Result[Int]]) -> String
  case Task.await(task)
    ok(count) -> "#{count} fit"
    error(e) -> e.message.split(":").take(2).join(":")
  end
end

# The side +z of the white cube: its first six indexes, and three of them again, so
# that their number is odd.
def sheet() -> Bytes
  data = Other.cube()
  vertices = data.slice(8, 28 * 24)
  indexes = [data.slice(8 + 28 * 24, 12), data.slice(8 + 28 * 24, 6)]
  Bytes.concat([data.take(4), Bytes.from_list([9, 0, 0, 0]).unwrap!, vertices] + indexes)
end

# The white cube with a color for each side: it has four vertices for each, of
# 28 bytes, after 8 bytes of counts.
def painted() -> Bytes
  data = Other.cube()
  vertices = (0..23).to_a.flat_map do |vertex|
    [data.slice(8 + 28 * vertex, 24), Bytes.from_list(PAINT[vertex / 4] + [255]).unwrap!]
  end
  Bytes.concat([data.take(8)] + vertices + [data.drop(8 + 28 * 24)])
end
