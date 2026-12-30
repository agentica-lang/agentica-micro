# The language of the phone, on the screen and in the log, and again each time
# that the user changes it: Back ends it.
import {Canvas, Event} from "../../boards/android/canvas"
import {Phone} from "../../boards/android/phone"

def show(language: String) -> Void
  puts(language)
  Canvas.clear(0xFF101820)
  Canvas.text(20.0, 80.0, 24.0, 0.0, 0xFFFFFFFF, language)
  Canvas.present()
end

def main() -> Void
  shown = ""
  event = Event.Idle
  while event != Event.Back
    language = Phone.language()
    if language != shown
      show(language)
      shown = language
    end

    Canvas.wait(1000)
    event = Canvas.event()
  end
end
