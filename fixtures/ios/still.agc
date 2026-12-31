# One frame, and a program that goes on with no other, for the check of the
# background in the simulator.
import {Canvas} from "../../boards/android/canvas"

def main() -> Void
  Canvas.clear(0xFF203040)
  Canvas.circle(201.0, 437.0, 100.0, 0xFFF0C030)
  Canvas.text(201.0, 700.0, 170.0, 0.5, 0xFFE05040, "T")
  Canvas.present()
  while true
    Canvas.wait(500)
    puts("shown")
  end
end
