# How many moving shapes a page draws at the full rate of the screen: the cells
# of one sheet, in five numbers, and then the mix of a game, normal and heavy.
# The page shows a line for each: the milliseconds that the program worked on a
# frame, the longest time from one frame to the next, and the frames a second.
import {Canvas} from "../../boards/android/canvas"

STEP_NS = 5000000000
# The start of a step is for the change to it.
SKIPPED_NS = 500000000

struct Crowd
  name: String
  sprites: Int
  circles: Int
  lines: Int
  texts: Int
end

def main() -> Void
  image = tile(0)
  sheet = Canvas.sheet(image, 1, 16, 0, 16.0, 0.5)
  [100, 250, 500, 1000, 2000].each(->(count) { measure("#{count} cells", ->(time) { cells(sheet, count, time) }) })
  images = (0..7).to_a.map(&tile)
  [
    Crowd(name: "normal", sprites: 60, circles: 60, lines: 40, texts: 10),
    Crowd(name: "heavy", sprites: 600, circles: 900, lines: 225, texts: 20),
  ].each(->(crowd) { measure(crowd.name, ->(time) { mix(crowd, images, time) }) })

  puts("measured")
end

def measure(name: String, draw: Fn[Float, Void]) -> Void
  start = Time.monotonic_ns() + SKIPPED_NS
  now = Time.monotonic_ns()
  last = start
  frames = 0
  busy = 0
  longest = 0
  while now < start + STEP_NS
    Canvas.clear(0xFF203040)
    draw.call(((now / 1000000) % 100000).to_f / 1000.0)
    worked = Time.monotonic_ns() - now
    Canvas.present()
    now = Time.monotonic_ns()
    if now > start
      frames = frames + 1
      busy = busy + worked
      longest = [longest, now - last].max.unwrap!
      last = now
    end
  end
  puts("#{name}: work #{ms(busy / frames)} ms, longest #{ms(longest)} ms, #{frames * 1000000000 / (last - start)} fps")
end

def cells(sheet: Canvas.Sheet, count: Int, time: Float) -> Void
  wide = Canvas.width()
  high = Canvas.height()
  for i in 0..(count - 1)
    x = wide * part(i.to_f * 0.618034 + time * 0.05)
    y = high * part(i.to_f * 0.414214 + time * 0.03)
    Canvas.cell(sheet, 0, x, y, 1.0, time * 90.0 + i.to_f, 0xFFFFFFFF)
  end
end

# Each kind of shape among the others, as in a game: a frame of all the circles
# and then all the sprites would hide what a change costs.
def mix(crowd: Crowd, images: List[Canvas.Image], time: Float) -> Void
  wide = Canvas.width() - 40.0
  high = Canvas.height() - 40.0
  for i in 0..([crowd.sprites, crowd.circles].max.unwrap! - 1)
    x = 20.0 + wide * part(i.to_f * 0.618034 + time * 0.02)
    y = 20.0 + high * part(i.to_f * 0.414214)
    if i < crowd.circles
      Canvas.circle(x, y + 6.0, 4.0 + (i % 9).to_f, 0x80000000 + i * 1997)
    end
    if i < crowd.sprites
      Canvas.sprite(images[i % 8], x - 8.0, y - 10.0, 16.0, 16.0)
    end
    if i < crowd.lines
      Canvas.line(x - 8.0, y - 13.0, x + 8.0, y - 13.0, 2.0, 0xFF60E060)
    end
  end

  for i in 0..(crowd.texts - 1)
    Canvas.text(20.0, 40.0 + 20.0 * i.to_f, 16.0, 0.0, 0xFFFFFFFF, "line #{i}: #{(time * 1000.0).floor}")
  end
end

def part(x: Float) -> Float = x - x.floor.to_f

# A checked tile of 16 by 16 pixels, with a clear corner.
def tile(number: Int) -> Canvas.Image
  pixels = (0..255).to_a.map(->(place) { texel(place, number) })
  Canvas.image(16, Bytes.from_list(pixels).unwrap!, [0, 0xFF205080 + number * 0x180800, 0xFFE0C040])
end

def texel(place: Int, number: Int) -> Int
  return 0 if place % 16 + place / 16 < 6
  1 + (place / 4 + place / 64 + number) % 2
end

def ms(ns: Int) -> Float = (ns / 10000).to_f / 100.0
