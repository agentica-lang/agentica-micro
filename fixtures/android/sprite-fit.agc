import {Canvas} from "../../boards/android/canvas"

def fill(image: Canvas.Image) -> Result[Int]
  # A rect (7 words) and a circle (5) are 12: what is left is a whole
  # number of sprites, so the last one fits in exactly its 13 words.
  Canvas.rect(0.0, 0.0, 1.0, 1.0, 0.0, 1)
  Canvas.circle(0.0, 0.0, 1.0, 1)
  while true
    Canvas.sprite(image, 0.0, 0.0, 1.0, 1.0)
  end
  ok(0)
end

def main() -> Void
  image = Canvas.image(2, Bytes.from_list([0, 1, 2, 1, 0, 2]).unwrap!, [0, 0xFFFF0000, 0xFF00FF00])
  puts(Task.await(Task.spawn(&fill, image)))
  Canvas.present()
end
