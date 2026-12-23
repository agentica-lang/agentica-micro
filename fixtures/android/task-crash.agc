import {Canvas, Event} from "../../boards/android/canvas"

def crash() -> Void
  Canvas.polygon([], 8)
end

def main() -> Void
  puts("x" + "é" * 3000)
  _ = Task.spawn(&crash)
  Canvas.present_waits(true)
  Canvas.present()
  Canvas.present()
  if Canvas.event() == Event.Back
    System.exit(3)
  end
end
