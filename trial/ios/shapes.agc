# Trial: each kind of shape, an image and an animation, with no text.
import {Canvas, Event} from "../../boards/android/canvas"
import {AndroidCanvas as Android} from "pkg/canvas-android/canvas"

def main() -> Void
  puts("vulkan #{vulkan()}, screen #{Canvas.width()} by #{Canvas.height()}")
  # A clear color alone comes first.
  start = Time.monotonic_ns()
  while Time.monotonic_ns() < start + 3000000000
    Canvas.clear(0xFF2060A0)
    Canvas.present()
  end
  puts("shapes")
  run(tile())
end

def vulkan() -> Bool
  for _ in 1..60
    return true if Android.vulkan(true)
    Canvas.clear(0xFF000000)
    Canvas.present()
  end
  false
end

def run(image: Canvas.Image) -> Void
  begun = Time.monotonic_ns()
  start = begun
  last = start
  longest = 0
  frames = 0
  touch = [-100.0, -100.0]
  while true
    event = Canvas.event()
    while event != Event.Idle
      puts(event)
      case event
        Event.Down(_, x, y) -> touch = [x, y]
        Event.Move(_, x, y) -> touch = [x, y]
        _ -> nil
      end
      event = Canvas.event()
    end
    draw(image, (Time.monotonic_ns() - begun).to_f / 1000000000.0, touch)
    Canvas.present()
    now = Time.monotonic_ns()
    frames = frames + 1
    longest = [longest, now - last].max.unwrap!
    last = now
    if frames % 120 == 0
      puts("#{frames} frames, mean #{ms((now - start) / 120)} ms, longest #{ms(longest)} ms")
      start = now
      longest = 0
    end
  end
end

def draw(image: Canvas.Image, time: Float, touch: List[Float]) -> Void
  wide = Canvas.width()
  Canvas.clear(0xFF203040)
  Canvas.rect(20.0, 80.0, wide - 40.0, 90.0, 20.0, 0xFFE05040)
  Canvas.rect(40.0, 130.0, wide - 80.0, 90.0, 0.0, 0x8040C0FF)
  Canvas.circle(90.0, 310.0, 55.0, 0xFFF0C030)
  Canvas.circle(130.0, 340.0, 55.0, 0x8020E060)
  Canvas.line(200.0, 260.0, wide - 30.0, 380.0, 8.0, 0xFFFFFFFF)
  Canvas.line(200.0, 380.0, wide - 30.0, 260.0, 2.0, 0xFFFF80FF)
  Canvas.polygon([40.0, 520.0, 110.0, 420.0, 180.0, 520.0], 0xFF60A0FF)
  Canvas.sprite(image, 210.0, 420.0, 128.0, 128.0)
  Canvas.sprite_atlas(image, 40.0, 560.0, 64.0, 64.0, 0, 0, 16, 16, time * 90.0, 0xFFFFFFFF)
  Canvas.circle(wide / 2.0 + (wide / 2.0 - 30.0) * Math.sin(time * 2.0), 680.0, 20.0, 0xFFFFFFFF)
  Canvas.circle(touch[0], touch[1], 30.0, 0xC0FF2020)
end

# A checked tile with a clear corner: red, green, blue and white in a row show
# a channel in the wrong place.
def tile() -> Canvas.Image
  pixels = (0..255).to_a.map(&texel)
  Canvas.image(16, Bytes.from_list(pixels).unwrap!, [0, 0xFFFF0000, 0xFF00FF00, 0xFF0000FF, 0xFFFFFFFF])
end

def texel(place: Int) -> Int
  return 0 if place % 16 + place / 16 < 6
  1 + (place % 16) / 4
end

def ms(ns: Int) -> Float = (ns / 10000).to_f / 100.0
