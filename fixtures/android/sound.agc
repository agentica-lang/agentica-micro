import {Sound} from "../../boards/android/sound"

def main() -> Void
  Sound.play_music("theme.ogg", 0.5, true)
  beep = Sound.load("beep.wav")
  first = Sound.play(beep, 0.5, 1.0)
  second = Sound.play(beep, 1.0, 2.0)
  puts("streams #{first} #{second}")
  Sound.stop(first)
  Sound.stop(first)
  beep = Sound.load("beep.wav")
  puts("reloaded")
  puts(Sound.play(beep, 0.25, 0.5))
  Sound.music_volume(0.25)
  Sound.pause_music()
  Sound.resume_music()
  Sound.play_music("theme.ogg", 1.0, false)
  Sound.stop_music()
end
