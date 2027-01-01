# PNGs that `Canvas.load` takes and files that it refuses, for the tests and the
# check in the simulator. It loads them again for every frame until the app
# is closed, and says so now and then.
import {Canvas} from "../../boards/android/canvas"

def main() -> Void
  names = [
    "missing.png",
    "../program.agcb",
    "deeper",
    "deeper/gray tones.png/none.png",
    "empty.png",
    "no pixels.png",
    "cut.png",
    "photo.jpg",
    "photo.webp",
    "too large.png",
    "largest.png",
  ]

  names.each do |name| puts("#{name}: #{Task.await(loading(name))}") end

  # Two at once, of the same file.
  both = [loading("deeper/gray tones.png"), loading("deeper/gray tones.png")]
  puts("both: #{both.map { |task| Task.await(task) }}")
  Task.cancel(loading("deeper/gray tones.png"))
  frames = 0
  while true
    draw()
    frames = frames + 1
    if frames % 10 == 0
      puts("shown")
    end
  end
end

# In a task, as a refusal ends it.
def loading(name: String) -> Task[Result[Int]]
  Task.spawn do
    drop(Canvas.load(name))
    ok(0)
  end
end

def drop(_: Canvas.Image) -> Void
end

def draw() -> Void
  Canvas.clear(0xFF203040)
  picture("soft.png", 20.0, 100.0)
  picture("profile.png", 210.0, 100.0)
  picture("deeper/gray tones.png", 20.0, 300.0)
  # Palettes of 2 and 8 bits with an alpha for some of the colors, and a color that
  # stands for clear.
  picture("palette.png", 20.0, 500.0)
  picture("palette8.png", 210.0, 680.0)
  picture("key.png", 20.0, 680.0)
  # It ends after the upper half.
  picture("half.png", 210.0, 500.0)
  # Five of these have no room, so the frames give theirs back.
  picture("large.png", 210.0, 300.0)
  Canvas.present()
end

def picture(name: String, x: Float, y: Float) -> Void
  Canvas.sprite(Canvas.load(name), x, y, 160.0, 160.0)
end
