import {Canvas} from "../../boards/android/canvas"

def show() -> Void
  Canvas.present()
end

def main() -> Void
  first = Task.spawn(&show)
  _ = Task.spawn(&show)
  Task.sleep(0)
  Task.cancel(first)
  puts("Cancelled")
  Canvas.clear(7)
  Canvas.present()
end
