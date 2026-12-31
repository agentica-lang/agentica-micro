# Trial: `fixtures/android/scene.agc` with no text. Lit meshes that hide each other, a robot of joined parts, and the shapes of
# Canvas over them. A touch on the left half sends Vulkan away: `available`
# says so, and the program goes on with Canvas alone. Back leaves.
import {Canvas, Event} from "../../boards/android/canvas"
import {AndroidCanvas as Android} from "pkg/canvas-android/canvas"
import {Scene} from "../../boards/android/scene"
import Shapes from "../../fixtures/android/shapes"

WHITE = 0xFFFFFFFF
SKY = 0xFF203040

struct Meshes
  floor: Scene.Mesh
  block: Scene.Mesh
  ball: Scene.Mesh
  arm: Scene.Mesh
end

def main() -> Void
  puts("vulkan #{Shapes.vulkan()}")
  meshes = Meshes(
    floor: Scene.mesh(Shapes.box(12.0, 0.5, 12.0, 0.0, [90, 160, 90])),
    block: Scene.mesh(Shapes.box(1.0, 1.0, 1.0, 1.0, [255, 255, 255])),
    ball: Scene.mesh(Shapes.ball(12, [255, 255, 255])),
    arm: Scene.mesh(Shapes.box(0.35, 1.2, 0.35, 0.1, [230, 230, 240]))
  )
  Scene.camera(0.0, 6.0, 11.0, 0.0, 1.0, 0.0, 60.0)
  Scene.light(-1.0, -2.0, -1.5, 0xFFC0C0B0, 0xFF505060)
  run(meshes)
end

def run(meshes: Meshes) -> Void
  start = Time.monotonic_ms()
  had = Scene.available()
  while true
    event = Canvas.event()
    case event
      Event.Back -> return
      Event.Down(_, x, _) if x < Canvas.width() / 2.0 -> Android.vulkan(false)
      _ -> nil
    end
    has = Scene.available()
    if has != had
      puts("available #{has}")
    end
    had = has
    Canvas.clear(SKY)
    if has
      draw(meshes, (Time.monotonic_ms() - start).to_f / 1000.0)
    end
    over(has)
    Canvas.present()
  end
end

def draw(meshes: Meshes, time: Float) -> Void
  Scene.draw(meshes.floor, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, WHITE)
  # Each of the three hides a part of the next one, and the floor its foot.
  Scene.draw(meshes.block, -3.0, 0.0, 2.0, 30.0, 0.0, 0.0, 1.5, 0xFFE05040)
  Scene.draw(meshes.block, -3.6, -0.5, 0.0, 10.0, 0.0, 0.0, 3.0, 0xFF4070E0)
  Scene.draw(meshes.ball, -2.0, 1.0, -0.6, 0.0, 0.0, 0.0, 1.3, 0xFFF0C030)
  robot(meshes, 2.0, 1.0, time * 40.0, 40.0 * Math.sin(time * 4.0))
end

# A body, a head, and two arms with a hand each: the turn of a part is the one
# of its joint, and the body takes all of them with it.
def robot(meshes: Meshes, x: Float, z: Float, yaw: Float, swing: Float) -> Void
  body = Scene.draw(meshes.block, x, 0.6, z, yaw, 0.0, 0.0, 1.4, 0xFFB0B0C0)
  _ = Scene.part(body, meshes.ball, 0.0, 1.35, 0.0, 0.0, 0.0, 0.0, 0.35, 0xFFFFD0B0)
  _ = Scene.part(body, meshes.ball, 0.0, 1.4, 0.3, 0.0, 0.0, 0.0, 0.1, 0xFFFF2020)
  for side in [-1.0, 1.0]
    arm = Scene.part(body, meshes.arm, side * 0.7, 0.9, 0.0, 0.0, side * swing, side * 15.0, 0.8, 0xFF60A0FF)
    _ = Scene.part(arm, meshes.arm, 0.0, -1.0, 0.0, 0.0, -50.0, 0.0, 0.8, 0xFFFFA040)
  end
end

def over(has: Bool) -> Void
  Canvas.rect(16.0, 40.0, 180.0, 44.0, 12.0, 0xC0000000)
  Canvas.circle(Canvas.width() - 70.0, Canvas.height() - 90.0, 44.0, 0x80FFFFFF)
end
