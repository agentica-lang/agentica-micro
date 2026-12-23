import {Canvas} from "../../boards/android/canvas"

def square(side: Int) -> Canvas.Image
  pixels = "0".bytes
  while pixels.length < side * side
    pixels = pixels + pixels
  end
  Canvas.image(side, pixels, (0..48).map { |index| index })
end

def refused(columns: Int, pixels: List[Int]) -> Void
  puts(
    Task.await(
      Task.spawn do
        Canvas.image(columns, Bytes.from_list(pixels).unwrap!, [1, 2])
        ok(0)
      end,
    ),
  )
end

def main() -> Void
  square(2048)
  Canvas.present_waits(true)
  for _ in 0...40
    Canvas.sprite(square(1024), 0.0, 0.0, 9.0, 9.0)
    Canvas.present()
  end
  puts("dropped")
  refused(0, [0, 1])
  refused(3, [0, 1])
  refused(2, [])
  refused(2049, (0...2049).map { |_| 0 })
  refused(1, (0...2049).map { |_| 0 })
  refused(2, [0, 2])
  held: List[Canvas.Image] = []
  while true
    held = held.push(square(1024))
    puts("held #{held.size}")
  end
end
