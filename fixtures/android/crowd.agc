# What a crowded 2D frame costs, with Vulkan and with the Java painter: a
# normal frame, the same one behind a pause menu and behind a card of small
# buttons, whose large boxes are work for the GPU, and a heavy frame, for 15
# seconds each. The log
# (`adb logcat -s agentica`) has a line for each: the milliseconds that the
# program worked on a frame, the longest time from one frame to the next, and
# the frames a second.
import {Canvas} from "../../boards/android/canvas"
import {AndroidCanvas as Android} from "pkg/canvas-android/canvas"
import Shapes from "shapes"

NONE = Menu(high: 0.0, rows: 0, columns: 0)
NORMAL = Crowd(name: "normal", sprites: 60, circles: 60, lines: 40, texts: 10, menu: NONE)
MENU = Crowd(name: "menu", sprites: 60, circles: 60, lines: 40, texts: 10, menu: Menu(high: 0.42, rows: 3, columns: 1))
CARD = Crowd(name: "card", sprites: 60, circles: 60, lines: 40, texts: 10, menu: Menu(high: 0.36, rows: 4, columns: 2))
HEAVY = Crowd(name: "heavy", sprites: 600, circles: 900, lines: 225, texts: 20, menu: NONE)

struct Crowd
  name: String
  sprites: Int
  circles: Int
  lines: Int
  texts: Int
  menu: Menu
end

# How much of the height it takes, and its buttons.
struct Menu
  high: Float
  rows: Int
  columns: Int
end

def main() -> Void
  images = (0..7).to_a.map(&tile)
  crowds = [NORMAL, MENU, CARD, HEAVY]
  # Each painter all at once: the menu comes over a light frame, for which a
  # phone may have lowered the clock of its GPU.
  if Shapes.vulkan()
    crowds.each(->(crowd) { measure("Vulkan", crowd, images) })
  end
  Android.vulkan(false)
  crowds.each(->(crowd) { measure("Java", crowd, images) })
  puts("measured")
end

def measure(painter: String, crowd: Crowd, images: List[Canvas.Image]) -> Void
  puts("start #{painter} #{crowd.name}")
  # The first half second is for the change of step.
  start = Time.monotonic_ns() + 500000000
  last = start
  now = Time.monotonic_ns()
  frames = 0
  busy = 0
  longest = 0
  while now < start + 15000000000
    draw(crowd, images, ((now / 1000000) % 100000).to_f / 1000.0)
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
  puts(
    "end #{painter} #{crowd.name}: #{frames} frames, work #{ms(busy / frames)} ms, longest #{ms(longest)} ms, #{frames * 1000000000 / (last - start)} fps",
  )
end

# Each kind of shape among the others, as the parts of a unit are: a frame of
# all the circles and then all the sprites would hide what a change costs.
def draw(crowd: Crowd, images: List[Canvas.Image], time: Float) -> Void
  Canvas.clear(0xFF203040)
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
    Canvas.text(20.0, 40.0 + 24.0 * i.to_f, 16.0, 0.0, 0xFFFFFFFF, "line #{i}")
  end
  if crowd.menu.rows > 0
    draw_menu(crowd.menu)
  end
end

def draw_menu(menu: Menu) -> Void
  wide = Canvas.width()
  high = Canvas.height()
  Canvas.rect(0.0, 0.0, wide, high, 0.0, 0xA0000000)
  top = high * (0.5 - menu.high / 2.0)
  plate(wide * 0.1, top, wide * 0.8, high * menu.high, 20.0, 0xFF304058)
  Canvas.text(wide * 0.5, top + high * 0.05, 26.0, 0.5, 0xFFFFFFFF, "A title")
  w = (wide * 0.7) / menu.columns.to_f
  h = (high * (menu.high - 0.1)) / menu.rows.to_f
  for i in 0..(menu.rows * menu.columns - 1)
    x = wide * 0.15 + w * (i % menu.columns).to_f
    y = top + high * 0.08 + h * (i / menu.columns).to_f
    plate(x + 4.0, y + 4.0, w - 8.0, h - 12.0, 12.0, 0xFF4080C0)
    Canvas.text(x + w * 0.5, y + h * 0.5, 18.0, 0.5, 0xFFFFFFFF, "button #{i}")
  end
end

# A shadow, a border, a face and the light on its upper part.
def plate(x: Float, y: Float, w: Float, h: Float, radius: Float, color: Int) -> Void
  Canvas.rect(x - 3.0, y - 1.0, w + 6.0, h + 8.0, radius + 3.0, 0x50000000)
  Canvas.rect(x, y, w, h, radius, 0xFF101820)
  Canvas.rect(x + 2.0, y + 2.0, w - 4.0, h - 4.0, radius - 2.0, color)
  Canvas.rect(x + 4.0, y + 4.0, w - 8.0, h * 0.4, radius - 4.0, 0x20FFFFFF)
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
