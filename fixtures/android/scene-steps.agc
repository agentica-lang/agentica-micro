# What 3D costs: more and more parts of one mesh, then parts that have a mesh
# each, then more and more triangles, each step for 4 seconds. The log
# (`adb logcat -s agentica`) has a line for each: the milliseconds that the
# program worked on a frame, the longest time from one frame to the next, and
# the frames a second.
import {Canvas} from "../../boards/android/canvas"
import {Scene} from "../../boards/android/scene"
import Shapes from "shapes"

struct Step
  parts: Int
  meshes: Int
  rings: Int
end

def main() -> Void
  if !Shapes.vulkan()
    puts("no Vulkan: nothing to measure")
    return
  end
  Scene.camera(0.0, 30.0, 34.0, 0.0, 0.0, 2.0, 60.0)
  same = [0, 10, 50, 100, 200, 400, 800, 1600].map(->(parts) { Step(parts: parts, meshes: 1, rings: 2) })
  apart = [100, 150].map(->(parts) { Step(parts: parts, meshes: parts, rings: 2) })
  big = [5, 10, 20, 40].map(->(rings) { Step(parts: 50, meshes: 1, rings: rings) })
  (same + apart + big).each do |step|
    data = Shapes.ball(step.rings, [255, 255, 255])
    measure(step, (1..step.meshes).to_a.map(->(_) { Scene.mesh(data) }))
  end
  puts("measured")
end

def measure(step: Step, meshes: List[Scene.Mesh]) -> Void
  # The first half second is for the change of step.
  start = Time.monotonic_ns() + 500000000
  last = start
  now = Time.monotonic_ns()
  frames = 0
  busy = 0
  longest = 0
  while now < start + 4000000000
    Canvas.clear(0xFF203040)
    crowd(step.parts, meshes, (now / 1000000).to_f / 20.0)
    Canvas.text(20.0, 60.0, 18.0, 0.0, 0xFFFFFFFF, "#{step.parts} parts")
    worked = Time.monotonic_ns() - now
    Canvas.present()
    now = Time.monotonic_ns()
    if now > start
      frames = frames + 1
      busy = busy + worked
      longest = [longest, now - last].max.unwrap!
      last = now
    end
  end
  triangles = step.parts * 4 * step.rings * step.rings
  puts("#{step.parts} parts, #{step.meshes} meshes, #{triangles} triangles: work #{ms(busy / frames)} ms, longest #{ms(longest)} ms, #{frames * 1000000000 / (last - start)} fps")
end

def crowd(count: Int, meshes: List[Scene.Mesh], yaw: Float) -> Void
  for i in 0..count - 1
    x = (i % 40).to_f - 19.5
    z = (i / 40).to_f - 19.5
    Scene.draw(meshes[i % meshes.length], x, 0.0, z, yaw, 20.0, 0.0, 0.45, 0xFF80C0FF)
  end
end

def ms(ns: Int) -> Float = (ns / 10000).to_f / 100.0
