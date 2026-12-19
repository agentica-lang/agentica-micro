import {Canvas} from "../../boards/android/canvas"

def fill(image: Canvas.Image) -> Result[Int]
  # A line of text with one character is 8 words: what is left is a
  # whole number of sprites, so the last one fits in exactly its 14 words.
  Canvas.text(0.0, 0.0, 1.0, 0.0, 1, "a")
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
