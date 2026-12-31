# Texts, for the check in the simulator: the three ways to align one, an
# accent, emoji, and letters almost as large as their image. The frame with a
# text that is wider than the image is not shown.
import {Canvas} from "../../boards/android/canvas"

def main() -> Void
  Canvas.clear(0xFFFF00FF)
  Canvas.text(20.0, 200.0, 20.0, 0.0, 0xFFFFFFFF, (1..2000).to_a.map(->(_) { "long" }).join(" "))
  Canvas.present()
  Canvas.clear(0xFF203040)
  Canvas.text(20.0, 170.0, 100.0, 0.0, 0xFF60E080, "É")
  for row in 0..2
    Canvas.text(201.0, 170.0 + 80.0 * row.to_f, 80.0, 0.5 * row.to_f, 0xFFE05040, "HH")
  end
  # With no letters, they are no reason to refuse the frame.
  Canvas.text(20.0, 300.0, 80.0, 0.0, 0xFFFFFFFF, "")
  Canvas.text(20.0, 300.0, 80.0, 0.0, 0xFFFFFFFF, "   ")
  Canvas.text(20.0, 440.0, 80.0, 0.0, 0x80FFFFFF, "H1")
  Canvas.text(382.0, 440.0, 80.0, 1.0, 0xFF40C0FF, "I🟥")
  Canvas.text(20.0, 540.0, 80.0, 0.0, 0x80FFFFFF, "🟦")
  Canvas.text(382.0, 490.0, 24.0, 1.0, 0xFFFFFFFF, "Año 2026, 你好, مرحبا")
  Canvas.text(382.0, 530.0, 16.0, 1.0, 0xFFFFFFFF, "Small letters 👋🏽 👩‍👩‍👧 ❤️ fly")
  Canvas.text(201.0, 850.0, 400.0, 0.5, 0x40FFFFFF, "T")
  Canvas.present()
  Canvas.wait(100)
  puts("shown")
  System.exit(3)
end
