import {Canvas} from "../../boards/android/canvas"
import {AndroidCanvas as Android} from "pkg/canvas-android/canvas"

def show(frame: Int) -> Void
  Canvas.clear(frame)
  Canvas.present()
end

# Says each event, so the test knows when the program has done all it can.
def answer() -> Void
  while true
    Canvas.wait(3600000)
    puts(Canvas.event())
  end
end

def main() -> Void
  _ = Task.spawn(&answer)
  show(1)
  puts("one")
  show(2)
  puts("two")
  Canvas.present_waits(true)
  show(3)
  puts("three")
  Canvas.present_waits(false)
  show(4)
  puts("four")
  puts("vulkan #{Android.vulkan(true)}")
  for frame in 5..500
    show(frame)
  end
end
