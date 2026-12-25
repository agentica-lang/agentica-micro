# Prints what `Canvas.event` gives, for the check of the input of the page.
import {Canvas, Event} from "../../boards/android/canvas"

def main() -> Void
  puts("size #{Canvas.width()} #{Canvas.height()}")
  Canvas.clear(0xFF203040)
  Canvas.present()
  backs = 0
  while backs < 2
    Canvas.wait(60000)
    event = Canvas.event()
    puts(told(event))
    if event == Event.Back
      backs += 1
    end
  end
end

def told(event: Event) -> String
  case event
    Event.Down(id, x, y) -> "Down #{id} #{x} #{y}"
    Event.Move(id, x, y) -> "Move #{id} #{x} #{y}"
    Event.Up(id, x, y) -> "Up #{id} #{x} #{y}"
    Event.Text(text) -> "Text #{text}"
    Event.Backspace -> "Backspace"
    Event.Enter -> "Enter"
    Event.Back -> "Back"
    Event.Resize -> "Resize #{Canvas.width()} #{Canvas.height()}"
    _ -> "other"
  end
end
