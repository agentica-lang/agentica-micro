# `Sound` in the app: `sound.py` has the tones that each step gives. In the last
# one the check interrupts the sound and then hides the app, and the program ends
# a while after it is back.
import {Canvas} from "../../boards/android/canvas"
import {Sound} from "../../boards/android/sound"

def main() -> Void
  puts("a frame with no sound: #{frames(1000)} ms")
  clips()
  tracks()
  Sound.play_music("sounds/steps.wav", 1.0, true)
  puts("steps")
  away()
end

def clips() -> Void
  tones = timed("two-tones.ogg")
  start = Time.monotonic_ms()
  # The engine starts: only the last one sounds.
  Sound.play(tones, 0.5, 1.0)
  Sound.play(tones, 0.5, 2.0)
  Sound.play(tones, 0.5, 0.5)
  puts("play two-tones.ogg: #{Time.monotonic_ms() - start} ms")
  puts("a frame while the engine starts: #{frames(4000)} ms")
  clip = timed("limit.wav")
  last = 0
  for n in 0...8
    last = Sound.play(clip, 0.1, 0.5 + n.to_f / 20.0)
  end
  Task.sleep(1000)
  last = Sound.play(clip, 0.1, 2.0)
  Task.sleep(1000)
  Sound.stop(last)
  Task.sleep(1000)
  clip = tones
  Task.sleep(1000)
end

def timed(name: String) -> Sound.Clip
  start = Time.monotonic_ms()
  clip = Sound.load("sounds/#{name}")
  puts("load #{name}: #{Time.monotonic_ms() - start} ms")
  clip
end

# Draws for so long, and gives the longest time from one frame to the next.
def frames(time: Int) -> Int
  start = Time.monotonic_ms()
  last = start
  longest = 0
  while last - start < time
    Canvas.clear(0xFF203040)
    Canvas.present()
    now = Time.monotonic_ms()
    if now - last > longest
      longest = now - last
    end
    last = now
  end
  longest
end

def tracks() -> Void
  Sound.play_music("sounds/theme.ogg", 0.5, true)
  puts("a frame while music starts: #{frames(5000)} ms")
  Sound.play_music("sounds/theme.mp3", 0.5, true)
  Task.sleep(5000)
  Sound.music_volume(1.0)
  Task.sleep(1000)
  Sound.pause_music()
  Task.sleep(1000)
  Sound.resume_music()
  Task.sleep(1000)
  Sound.play_music("sounds/broken.wav", 1.0, true)
  Task.sleep(1000)
  Sound.play_music("sounds/theme.wav", 0.5, false)
  Task.sleep(1500)
end

# Until the program stood still for long. The clip that sounds then has nearly 5
# seconds left.
def away() -> Void
  clip = Sound.load("sounds/limit.wav")
  before = Time.monotonic_ms()
  ticks = 0
  while Time.monotonic_ms() - before < 3000
    before = Time.monotonic_ms()
    if ticks % 50 == 0
      Sound.play(clip, 0.1, 1.0)
    end
    ticks += 1
    Task.sleep(100)
  end
  Task.sleep(4000)
end
