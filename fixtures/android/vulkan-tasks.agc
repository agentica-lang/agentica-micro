import {Canvas} from "../../boards/android/canvas"

# Says each event, so the test knows when the program has done all it can.
def answer() -> Void
  while true
    Canvas.wait(3600000)
    puts(Canvas.event())
  end
end

def ask() -> Void
  puts("vulkan #{Canvas.vulkan(true)}")
end

def main() -> Void
  _ = Task.spawn(&answer)
  Canvas.present()
  _ = Task.spawn(&ask)
  Task.sleep(0)
  Canvas.vulkan(false)
  Task.sleep(0)
  _ = Task.spawn(&ask)
  for frame in 2..50
    Canvas.present()
    puts("frame #{frame}")
  end
end
