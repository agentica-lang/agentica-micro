# Frames that Vulkan leaves to the Java painter, among others that it draws:
# one of a kind alone, and three in a row. Each frame has its number in ten
# bars, white for a 1, so a film of the screen shows if one is lost, or black.
# First 20 frames a second, then as many as the screen takes.
import {Canvas} from "../../boards/android/canvas"
import {AndroidCanvas as Android} from "pkg/canvas-android/canvas"
import Shapes from "shapes"

def main() -> Void
  puts("Vulkan #{Shapes.vulkan()}")
  for n in 0..999
    draw(n)
    turn = n % 40
    if turn == 8
      crossed()
    elsif turn == 18 || (turn >= 28 && turn <= 30)
      texts()
    else
      Canvas.text(20.0, 60.0, 16.0, 0.0, 0xFFFF0000, "frame #{n}")
    end
    Canvas.present()
    if n < 200
      Canvas.wait(50)
    end
  end
  puts("Vulkan #{Android.vulkan(true)}")
end

def draw(n: Int) -> Void
  Canvas.clear(0xFF2040A0)
  wide = Canvas.width() / 10.0
  bit = 1
  for i in 0..9
    if (n / bit) % 2 == 1
      Canvas.rect(wide * i.to_f, 200.0, wide, 200.0, 0.0, 0xFFFFFFFF)
    end
    bit = bit * 2
  end
end

def crossed() -> Void
  Canvas.polygon([20.0, 500.0, 120.0, 600.0, 120.0, 500.0, 20.0, 600.0], 0xFF60E060)
end

def texts() -> Void
  for i in 0..9
    Canvas.text(20.0, 560.0 + 20.0 * i.to_f, 140.0 + i.to_f, 0.0, 0xFF60E060, "a text")
  end
end
