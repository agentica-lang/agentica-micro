# One still frame of round shapes: small, large, translucent, one over
# another, a line of length zero and a radius past half of the side. The Java
# painter shows it for four seconds, then Vulkan, twice; the log
# (`adb logcat -s agentica`) says which. A capture of each is the same picture.
import {Canvas} from "../../boards/android/canvas"
import Shapes from "shapes"

def main() -> Void
  sprite = Canvas.image(2, Bytes.from_list([0, 1, 1, 0]).unwrap!, [0xFFF0F0F0, 0xFF3060C0])
  for _ in 1..2
    Canvas.vulkan(false)
    show("Java", sprite)
    if Shapes.vulkan()
      show("Vulkan", sprite)
    end
  end
end

def show(painter: String, sprite: Canvas.Image) -> Void
  for _ in 1..3
    draw(sprite)
    Canvas.present()
  end
  puts("shown #{painter}")
  Canvas.wait(4000)
end

def draw(sprite: Canvas.Image) -> Void
  Canvas.clear(0xFF203040)
  Canvas.circle(-900.0, 700.0, 1000.0, 0x40FF8040)
  Canvas.circle(200.0, 20700.0, 20000.0, 0xFF305030)
  Canvas.rect(-20.0, 640.0, 300.0, 400.0, 30.0, 0x6040A0FF)
  [0.3, 0.5, 1.0, 1.5, 2.0, 3.0, 5.0, 8.0, 13.0, 21.0, 34.0].each_with_index do |radius, i|
    Canvas.circle(20.0 + i.to_f * i.to_f * 3.3, 60.0, radius, 0xFFFFD040)
    Canvas.line(20.0 + i.to_f * 33.0, 110.0, 40.0 + i.to_f * 33.0, 150.0 - i.to_f * 4.0, radius / 2.0, 0xFF60E0A0)
    Canvas.line(20.0 + i.to_f * 34.3, 190.0, 20.0 + i.to_f * 34.3, 190.0, radius, 0xFFFF6080)
    Canvas.rect(12.0 + i.to_f * 35.3, 230.0, 30.0, 18.4, radius, 0xFFC0C0FF)
  end

  for i in 0..5
    Canvas.sprite(sprite, 30.0 + i.to_f * 40.0, 290.0, 40.0, 40.0)
    Canvas.circle(40.0 + i.to_f * 24.0, 330.0, 24.0, 0x60FF4040 + i * 0x2000)
    Canvas.line(30.0 + i.to_f * 40.0, 400.0, 90.0 + i.to_f * 40.0, 440.0, 12.0, 0x8040FF80)
    Canvas.rect(30.0 + i.to_f * 30.5, 480.0, 50.0, 50.0, 14.0, 0x70FFFFFF)
    Canvas.rect(30.0 + i.to_f * 20.3, 560.0, 20.3, 20.3, 0.0, 0xFF806040)
  end
  Canvas.polygon([300.0, 480.0, 380.0, 500.0, 340.0, 560.0], 0xFFFB923C)
end
