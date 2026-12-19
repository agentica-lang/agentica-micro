import {Canvas} from "../../boards/android/canvas"

def fill(image: Canvas.Image) -> Result[Int]
  # No words before the sprites: 12 words are left over at the end, and
  # a sprite needs 13, so the frame stops 12 short of the limit.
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
