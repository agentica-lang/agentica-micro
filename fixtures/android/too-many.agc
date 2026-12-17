import {Canvas} from "../../boards/android/canvas"

def fill() -> Void
  while true
    Canvas.line(0.0, 0.0, 1.0, 1.0, 1.0, 1)
  end
end

def main() -> Void
  task = Task.spawn { fill() }
  while task.alive?
    Task.sleep(5)
  end
  puts("Crashed")
  Canvas.present()
end
