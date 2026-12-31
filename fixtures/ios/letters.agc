# Texts, for the check in the simulator: the three ways to align one, an
# accent, emoji, other scripts and a large letter. Two that are larger than
# the image of the texts are left out of the frame. Those of the first frame have
# no room there together, and those of the second one start the image again.
import {Canvas} from "../../boards/android/canvas"

def main() -> Void
  Canvas.present_waits(true)
  Canvas.clear(0xFFFF00FF)
  ["B", "D", "H", "M", "W"].each(->(letter) { Canvas.text(20.0, 400.0, 300.0, 0.0, 0xFFFFFFFF, letter) })
  Canvas.present()
  Canvas.clear(0xFF203040)
  Canvas.text(20.0, 200.0, 20.0, 0.0, 0xFFFFFFFF, (1..2000).to_a.map(->(_) { "long" }).join(" "))
  Canvas.text(201.0, 870.0, 600.0, 0.5, 0xFFFFFFFF, "H")
  Canvas.rect(20.0, 760.0, 100.0, 40.0, 0.0, 0xFFF0C030)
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
  Canvas.text(201.0, 720.0, 170.0, 0.5, 0x40FFFFFF, "T")
  Canvas.present()
  Canvas.wait(100)
  puts("shown")
  System.exit(3)
end
