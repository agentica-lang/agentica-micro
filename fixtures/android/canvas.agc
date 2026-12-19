import {Canvas, Event} from "../../boards/android/canvas"

def main() -> Void
  Canvas.circle(9.0, 9.0, 9.0, 1)
  Canvas.clear(0xFF000000)
  Canvas.rect(1.0, 2.0, 3.0, 4.0, 5.0, 0x80FF0000)
  Canvas.circle(1.0, 2.0, 3.0, 0xFFFFFFFF)
  Canvas.line(1.0, 2.0, 3.0, 4.0, 5.0, 7)
  Canvas.polygon([0.0, 0.0, 1.0, 0.0, 0.0, 1.0], 8)
  Canvas.text(Canvas.width() / 2.0, Canvas.height(), 14.0, 0.5, 9, "hello")
  image = Canvas.image(2, Bytes.from_list([0, 1, 2, 1, 0, 2]).unwrap!, [0, 0xFFFF0000, 0x8000FF00])
  Canvas.sprite(image, 1.0, 2.0, 30.0, 40.0)
  Canvas.sprite(image, 1.0, 2.0, -30.0, 40.0)
  Canvas.sprite_atlas(image, 1.0, 2.0, -30.0, 40.0, 1, 0, 1, 3, 90.0, 0x80FF8040)
  Canvas.present()
  Canvas.clear(0xFF000000)
  Canvas.present()
  event = Canvas.event()
  while event != Event.Idle
    puts(event)
    event = Canvas.event()
  end
  puts(event)
end
