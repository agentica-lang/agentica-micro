import {Canvas, Event} from "../../boards/android/canvas"
import {AndroidCanvas as Android} from "pkg/canvas-android/canvas"

# One line of text: a tap opens the keyboard, enter prints the line and
# closes it, back leaves.

MAX_LENGTH = 20_000

def mark(open: Bool) -> String
  return "|" if open
  ""
end

def draw(text: String, open: Bool) -> Void
  shown = text.slice((text.length - 24).clamp(0, text.length), text.length.clamp(0, 24))
  Canvas.clear(0xFF0E0E14)
  Canvas.text(16.0, Canvas.height() - 60.0, 22.0, 0.0, 0xFFFFFFFF, "#{shown}#{mark(open)}")
  Canvas.text(16.0, Canvas.height() - 20.0, 14.0, 0.0, 0xFF8E8E9E, "#{text.length} characters, #{Canvas.height().round} dp")
  Canvas.present()
end

def main() -> Void
  text = ""
  open = false
  while true
    case Canvas.event()
      Event.Up(_, x, _) ->
        if x >= 0.0
          open = true
          Android.keyboard(true)
        end
      Event.Text(more) ->
        if text.length + more.length <= MAX_LENGTH
          text = "#{text}#{more}"
        end
      Event.Backspace -> text = text.slice(0, (text.length - 1).clamp(0, MAX_LENGTH))
      Event.Enter ->
        puts(text)
        open = false
        Android.keyboard(false)
      Event.Back -> return
      Event.Idle -> draw(text, open)
      _ -> next
    end
  end
end
