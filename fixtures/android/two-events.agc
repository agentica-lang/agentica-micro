import {Canvas} from "../../boards/android/canvas"

# A program's own Event, with one variant, beside the Canvas one: the
# adapter must tell them apart by their variant count, not refuse this
# program for the touches of the wrong Event.
enum Event
  Only(Int)
end

def main() -> Void
  puts(Event.Only(3))
  Canvas.present_waits(true)
  Canvas.clear(0xFF000000)
  Canvas.present()
  puts(Canvas.event())
end
