import {Canvas} from "../../boards/android/canvas"

# 1,024 pixels a side: four of them do not fit in the limit.
def big() -> Canvas.Image
  pixels = "0".bytes
  for _ in 0...20
    pixels = pixels + pixels
  end
  Canvas.image(1024, pixels, (0..48).map { |index| index })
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
  for _ in 0...40
    Canvas.sprite(big(), 0.0, 0.0, 9.0, 9.0)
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
    held = held.push(big())
    puts("held #{held.size}")
  end
end
