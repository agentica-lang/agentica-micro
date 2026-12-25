# One of each shape and then a failure, for the tests of the page: the last frame
# stays there.
import {Canvas} from "../../boards/android/canvas"

COLORS = [0x00000000, 0xFFE0C040, 0xFF4080C0, 0xFFC05050]

def main() -> Void
  # Four squares, the first of which is clear.
  image = Canvas.image(2, Bytes.from_list([0, 1, 2, 3]).unwrap!, COLORS)
  sheet = Canvas.sheet(image, 2, 1, 0, 40.0, 0.5)
  Canvas.record()
  Canvas.rect(0.0, 0.0, 20.0, 20.0, 0.0, 0xFF00FFFF)
  Canvas.circle(30.0, 10.0, 8.0, 0xFFFF00FF)
  layer = Canvas.keep()
  picture = Canvas.load("pictures/four squares.png")
  ["no name", "no picture", "too large"].each(&refused)
  Canvas.clear(0xFF000000)
  Canvas.present()
  Canvas.clear(0xFF203040)
  # Not drawn, and the others are: it crosses itself.
  Canvas.polygon([10.0, 10.0, 50.0, 50.0, 50.0, 10.0, 10.0, 50.0], 0xFFFFFFFF)
  Canvas.rect(10.0, 10.0, 40.0, 40.0, 0.0, 0xFFFF0000)
  Canvas.circle(30.0, 30.0, 10.0, 0x80FFFFFF)
  Canvas.rect(60.0, 10.0, 40.0, 40.0, 20.0, 0xFF00FF00)
  Canvas.line(110.0, 30.0, 150.0, 30.0, 10.0, 0xFF0000FF)
  Canvas.polygon([160.0, 10.0, 200.0, 10.0, 180.0, 50.0], 0xFFFF8000)
  Canvas.sprite(image, 210.0, 10.0, 40.0, 40.0)
  Canvas.cell(sheet, 1, 280.0, 30.0, 1.0, 0.0, 0xFF80FF80)
  Canvas.layer(layer, 10.0, 60.0, 2.0)
  Canvas.sprite(picture, 110.0, 60.0, 40.0, 40.0)
  # The bar of the H is in its middle.
  Canvas.text(200.0, 100.0, 50.0, 0.5, 0xFFFFFF00, "H")
  # Two large ones, which have their own programs of the GPU.
  Canvas.rect(0.0, 110.0, 300.0, 160.0, 0.0, 0x80000000)
  Canvas.rect(20.0, 120.0, 260.0, 160.0, 30.0, 0xFFFFFFFF)
  Canvas.present()
  Canvas.wait(20)
  puts(1 / (COLORS.length() - 4))
end

# In a task, as the refusal ends it.
def refused(name: String) -> Void
  loading = Task.spawn do
    drop(Canvas.load("pictures/#{name}.png"))
    ok(0)
  end

  puts("#{name}: #{Task.await(loading)}")
end

def drop(_: Canvas.Image) -> Void
end
