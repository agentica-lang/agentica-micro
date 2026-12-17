import {Canvas, Event} from "../../boards/android/canvas"

def main() -> Void
  Canvas.circle(9.0, 9.0, 9.0, 1)
  Canvas.clear(0xFF000000)
  Canvas.rect(1.0, 2.0, 3.0, 4.0, 5.0, 0x80FF0000)
  Canvas.circle(1.0, 2.0, 3.0, 0xFFFFFFFF)
  Canvas.line(1.0, 2.0, 3.0, 4.0, 5.0, 7)
  Canvas.polygon([0.0, 0.0, 1.0, 0.0, 0.0, 1.0], 8)
  Canvas.text(Canvas.width() / 2.0, Canvas.height(), 14.0, 0.5, 9, "hello")
  Canvas.clip(1.0, 2.0, 3.0, 4.0)
  Canvas.present()
  Canvas.present()
  event = Canvas.event()
  while event != Event.Idle
    puts(event)
    event = Canvas.event()
  end
  puts(event)
end
