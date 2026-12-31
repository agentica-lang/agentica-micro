# One frame for each size, with a mark in each corner, for the check of the
# background and of the sizes in the simulator. The program goes on with no other
# frame.
import {Canvas, Event} from "../../boards/android/canvas"

def main() -> Void
  draw()
  while true
    Canvas.wait(500)
    if Canvas.event() == Event.Resize
      draw()
    end
    puts("shown")
  end
end

def draw() -> Void
  width = Canvas.width()
  height = Canvas.height()
  Canvas.clear(0xFF203040)
  Canvas.rect(0.0, 0.0, 80.0, 80.0, 0.0, 0xFFF05050)
  Canvas.rect(width - 80.0, 0.0, 80.0, 80.0, 0.0, 0xFF50F050)
  Canvas.rect(0.0, height - 80.0, 80.0, 80.0, 0.0, 0xFF5050F0)
  Canvas.rect(width - 80.0, height - 80.0, 80.0, 80.0, 0.0, 0xFFF0F0F0)
  Canvas.circle(width / 2.0, height / 2.0, 100.0, 0xFFF0C030)
  Canvas.text(width / 2.0, height / 2.0 + 60.0, 170.0, 0.5, 0xFFE05040, "T")
  Canvas.present()
  puts("#{width.to_i} x #{height.to_i}")
end
