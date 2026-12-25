# The same picture drawn directly and with a layer, at two sizes, and what the
# calls refuse. The shapes are of each kind, over one another.
import {Canvas} from "../../boards/android/canvas"
import {AndroidCanvas as Android} from "pkg/canvas-android/canvas"

COLORS = [0x00000000, 0xFFE0C040, 0xFF4080C0, 0xFFC05050]

def tiles() -> Canvas.Image
  pixels = (0...128).map { |i| (i % 8 + i / 16) % 4 }
  Canvas.image(16, Bytes.from_list(pixels).unwrap!, COLORS)
end

# All the numbers are exact in 32 bits, so both ways give the same words.
def picture(image: Canvas.Image, x: Float, y: Float, scale: Float) -> Void
  at_x = ->(from: Float) { x + from * scale }
  at_y = ->(from: Float) { y + from * scale }
  Canvas.rect(at_x.call(0.0), at_y.call(0.0), 120.0 * scale, 90.0 * scale, 8.0 * scale, 0xFF305070)
  Canvas.sprite(image, at_x.call(8.0), at_y.call(8.0), 32.0 * scale, 16.0 * scale)
  Canvas.sprite_atlas(
    image,
    at_x.call(48.0),
    at_y.call(8.0),
    -24.0 * scale,
    24.0 * scale,
    8,
    0,
    8,
    8,
    30.0,
    0xC0FFFFFF,
  )

  Canvas.circle(at_x.call(24.0), at_y.call(56.0), 12.0 * scale, 0x80FF8040)
  Canvas.line(at_x.call(8.0), at_y.call(80.0), at_x.call(100.0), at_y.call(48.0), 4.0 * scale, 0xFF60E0A0)
  Canvas.polygon(
    [at_x.call(80.0), at_y.call(20.0), at_x.call(110.0), at_y.call(20.0), at_x.call(96.0), at_y.call(44.0)],
    0xFFFB923C,
  )

  Canvas.text(at_x.call(60.0), at_y.call(72.0), 16.0 * scale, 0.5, 0xFFFFFFFF, "layer 1")
end

# The image is dropped at the end: the layer has it.
def recorded(whole: Bool) -> Canvas.Layer
  image = tiles()
  Canvas.record()
  picture(image, 0.0, 0.0, 1.0)
  layer = Canvas.keep()
  return layer if whole
  Canvas.record()
  Canvas.layer(layer, -500.0, 4.0, 0.5)
  Canvas.keep()
end

def direct(x: Float, y: Float, scale: Float) -> Void
  Canvas.clear(0xFF203040)
  picture(tiles(), x, y, scale)
  Canvas.present()
end

def with_layer(layer: Canvas.Layer, x: Float, y: Float, scale: Float) -> Void
  Canvas.clear(0xFF203040)
  Canvas.layer(layer, x, y, scale)
  Canvas.present()
end

def nothing(layer: Canvas.Layer) -> Void
  endless = 1.0e308 * 10.0
  Canvas.record()
  empty = Canvas.keep()
  Canvas.clear(0xFF203040)
  Canvas.layer(empty, 0.0, 0.0, 1.0)
  for scale in [0.0, -1.0, endless, endless - endless]
    Canvas.layer(layer, 20.0, 20.0, scale)
  end
  Canvas.layer(layer, endless - endless, 20.0, 1.0)
  Canvas.layer(layer, 20.0, endless, 1.0)
  Canvas.layer(layer, -900.0, 20.0, 1.0)
  Canvas.layer(layer, 20.0, 1000.0, 1.0)
  Canvas.present()
end

# Runs `body` in a task, as each refusal ends one.
def refused(body: Fn[Void]) -> Void
  puts(
    Task.await(
      Task.spawn do
        body.call()
        ok(0)
      end,
    ),
  )
end

def misuse() -> Void
  Canvas.clear(0xFF203040)
  refused(-> { drop(Canvas.keep()) })
  for call in [
    -> { Canvas.record() },
    -> { Canvas.clear(1) },
    -> { Canvas.present() },
    -> { drop_number(Android.tree(0)) },
  ]
    refused(
      -> {
        Canvas.record()
        Canvas.circle(1.0, 1.0, 1.0, 1)
        call.call()
      },
    )
  end
  # The frame is as it was before the first of them.
  Canvas.circle(9.0, 9.0, 9.0, 9)
  Canvas.present()
end

def drop(_layer: Canvas.Layer) -> Void
end

def drop_number(_number: Int) -> Void
end

def dots(count: Int) -> Canvas.Layer
  Canvas.record()
  for _ in 0...count
    Canvas.circle(1.0, 1.0, 1.0, 1)
  end
  Canvas.keep()
end

def main() -> Void
  layer = recorded(true)
  inner = recorded(false)
  Canvas.wait(0)
  direct(20.5, 30.25, 1.0)
  with_layer(layer, 20.5, 30.25, 1.0)
  direct(-50.0, 300.0, 2.0)
  with_layer(layer, -50.0, 300.0, 2.0)
  # Recorded off the screen at half the size, and drawn on it at the double.
  direct(24.0, 38.0, 1.0)
  with_layer(inner, 1024.0, 30.0, 2.0)
  nothing(layer)
  misuse()
  # A layer that is dropped gives its room back, with that of its image.
  for _ in 1..40
    drop(dots(10000))
    Canvas.wait(0)
  end
  puts("dropped")
  held: List[Canvas.Layer] = []
  while true
    held = held.push(dots(10000))
    puts("held #{held.size}")
  end
end
