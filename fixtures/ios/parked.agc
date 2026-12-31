# The two ways to wait for the screen, for the tests of the run: an event that
# is long in coming, and the place of a frame that nobody takes.
import {Canvas} from "../../boards/android/canvas"

def main() -> Void
  Canvas.clear(0xFF203040)
  Canvas.present()
  Canvas.wait(3600000)
  Canvas.present()
end
