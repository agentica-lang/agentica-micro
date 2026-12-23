import {Canvas} from "../../boards/android/canvas"

def show() -> Void
  Canvas.present_waits(true)
  Canvas.present()
end

def main() -> Void
  Task.sleep(1)
  puts("Slept")
  _ = Task.spawn(&show)
  Task.sleep(1)
  puts("Slept beside a frame")
end
