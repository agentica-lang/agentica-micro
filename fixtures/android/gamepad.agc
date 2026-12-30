# At each touch, says what the controller in the place of the finger's number
# does, and where its axis x is. Back ends it.
import {Canvas, Event} from "../../boards/android/canvas"
import {Gamepad} from "../../boards/android/gamepad"

def main() -> Void
  event = Event.Idle
  while event != Event.Back
    case event
      Event.Down(pad, x, _) -> puts("#{Gamepad.connected(pad)} #{Gamepad.buttons(pad)} #{Gamepad.axis(pad, x.to_i.unwrap!)}")
      _ -> Canvas.wait(1000)
    end

    event = Canvas.event()
  end
end
