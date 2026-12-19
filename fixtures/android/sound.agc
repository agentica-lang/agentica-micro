import {Sound} from "../../boards/android/sound"

def main() -> Void
  beep = Sound.load("beep.wav")
  first = Sound.play(beep, 0.5, 1.0)
  second = Sound.play(beep, 1.0, 2.0)
  puts("streams #{first} #{second}")
  Sound.stop(first)
  Sound.stop(first)
  beep = Sound.load("beep.wav")
  puts("reloaded")
  puts(Sound.play(beep, 0.25, 0.5))
end
