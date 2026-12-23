import {Canvas} from "../../boards/android/canvas"

# A picture loaded again for each frame, and another task.
def main() -> Void
  _ = Task.spawn do puts("other") end
  for frame in 1..40
    Canvas.sprite(Canvas.load("tiles.png"), 0.0, 0.0, 9.0, 9.0)
    Canvas.present()
    puts("frame #{frame}")
  end
end
