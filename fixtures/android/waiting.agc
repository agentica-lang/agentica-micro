import {Canvas} from "../../boards/android/canvas"

def main() -> Void
  Task.spawn do
    Task.sleep(1)
    puts("beside")
  end
  Canvas.wait(3600000)
  puts(Canvas.event())
  puts("#{Canvas.height()} high")
  # The size changes here, before the wait.
  Canvas.present_waits(true)
  Canvas.present()
  Canvas.wait(3600000)
  puts(Canvas.event())
  puts("#{Canvas.height()} high")
  Canvas.wait(1)
  puts(Canvas.event())
  cancelled = Task.spawn do Canvas.wait(3600000) end
  Task.sleep(1)
  Task.cancel(cancelled)
  Canvas.wait(0)
  puts("again")
  Task.spawn do Canvas.wait(3600000) end
  Task.sleep(1)
  Canvas.wait(0)
end
