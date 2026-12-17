import {Canvas} from "../../boards/android/canvas"

def fill() -> Result[Int]
  while true
    Canvas.line(0.0, 0.0, 1.0, 1.0, 1.0, 1)
  end
  ok(0)
end

def main() -> Void
  puts(Task.await(Task.spawn(&fill)))
  Canvas.present()
end
