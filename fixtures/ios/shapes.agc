# Each kind of shape, for the check in the simulator. The texts of the first
# frame have no room together in their image, so some are left out. So are, in the
# last one, a text that is larger than the image and a polygon that crosses
# itself. That frame stays when the program is over.
import {Canvas} from "../../boards/android/canvas"

def main() -> Void
  Canvas.clear(0xFFFF00FF)
  ["B", "D", "H", "M", "W"].each(->(letter) { Canvas.text(20.0, 400.0, 300.0, 0.0, 0xFFFFFFFF, letter) })
  Canvas.present()
  image = tile()
  sheet = Canvas.sheet(image, 2, 8, 0, 64.0, 0.5)
  Canvas.record()
  Canvas.rect(0.0, 0.0, 20.0, 20.0, 0.0, 0xFF00FFFF)
  Canvas.circle(30.0, 10.0, 8.0, 0xFFFF00FF)
  layer = Canvas.keep()
  Canvas.clear(0xFF203040)
  Canvas.text(201.0, 870.0, 600.0, 0.5, 0xFFFFFFFF, "H")
  Canvas.rect(200.0, 760.0, 100.0, 40.0, 0.0, 0xFFF0C030)
  Canvas.rect(20.0, 80.0, 360.0, 90.0, 20.0, 0xFFE05040)
  Canvas.rect(40.0, 130.0, 320.0, 90.0, 0.0, 0x8040C0FF)
  Canvas.circle(90.0, 310.0, 55.0, 0xFFF0C030)
  Canvas.circle(130.0, 340.0, 55.0, 0x8020E060)
  Canvas.line(200.0, 260.0, 370.0, 380.0, 8.0, 0xFFFFFFFF)
  Canvas.line(200.0, 380.0, 370.0, 260.0, 2.0, 0xFFFF80FF)
  Canvas.polygon([40.0, 520.0, 110.0, 420.0, 180.0, 520.0], 0xFF60A0FF)
  Canvas.polygon([40.0, 720.0, 140.0, 800.0, 140.0, 720.0, 40.0, 800.0], 0xFF60A0FF)
  Canvas.sprite(image, 210.0, 420.0, 128.0, 128.0)
  Canvas.cell(sheet, 1, 90.0, 620.0, 1.0, 90.0, 0xFFFFFFFF)
  Canvas.layer(layer, 200.0, 580.0, 3.0)
  Canvas.present()
  Canvas.wait(100)
  puts("shown")
  System.exit(3)
end

# A tile with a clear corner: red, green, blue and white in a row show a
# channel in the wrong place.
def tile() -> Canvas.Image
  pixels = (0..255).to_a.map(&texel)
  Canvas.image(16, Bytes.from_list(pixels).unwrap!, [0, 0xFFFF0000, 0xFF00FF00, 0xFF0000FF, 0xFFFFFFFF])
end

def texel(place: Int) -> Int
  return 0 if place % 16 + place / 16 < 6
  1 + (place % 16) / 4
end
