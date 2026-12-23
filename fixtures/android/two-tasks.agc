import {Canvas} from "../../boards/android/canvas"

def show() -> Void
  Canvas.clear(6)
  Canvas.present()
end

def main() -> Void
  Canvas.clear(5)
  Canvas.present()
  waits = Task.spawn(&show)
  _ = Task.spawn(&show)
  Task.sleep(0)
  Task.cancel(waits)
  puts("Cancelled")
  Canvas.clear(7)
  Canvas.present()
end
