# What `Sound` refuses, and then many more clips than there may be at a time,
# each dropped with its play, for the memory of the app. `tones.py` makes the
# files.
import {Canvas} from "../../boards/android/canvas"
import {Sound} from "../../boards/android/sound"

def main() -> Void
  for name in ["none.wav", "broken.wav", "empty.wav", "over.wav", "long.wav"]
    says(name, Task.await(Task.spawn do clip(name) end))
  end
  for name in ["none.ogg", "over.ogg"]
    says(name, Task.await(Task.spawn do music(name) end))
  end
  load(20)
  Canvas.clear(0xFF203040)
  # The test on the PC ends here.
  Canvas.present()
  # Until nothing of them waits, and then until the check has the memory.
  Task.sleep(5000)
  puts("loaded")
  Task.sleep(5000)
  load(200)
  puts("made")
  Task.sleep(5000)
  puts("shown")
  while true
    Canvas.wait(500)
  end
end

def clip(name: String) -> Result[Void]
  _ = Sound.load("sounds/#{name}")
  ok()
end

def music(name: String) -> Result[Void]
  Sound.play_music("sounds/#{name}", 1.0, true)
  ok()
end

def says(name: String, result: Result[Void]) -> Void
  case result
    ok(_) -> puts("#{name}: it plays")
    error(e) -> puts("#{name}: #{e.message}")
  end
end

def load(times: Int) -> Void
  for _ in 0...times
    clip = Sound.load("sounds/limit.wav")
    Sound.play(clip, 0.1, 1.0)
    Task.sleep(1)
  end
end
