import {Screen} from "../../boards/esp32s3/screen"

def clean(text: String) -> String
  out = ""
  for c in text.chars
    if c == String.from_code(8)
      if out.length > 0
        out = out.slice(0, out.length - 1)
      end
    else
      out = out + c
    end
  end
  out
end

# Point of the rotating square/triangle at `rad` radians and
# `radius` from the panel centre (160, 116), as the firmware's
# draw-through-stdout commands expect.
def corner_x(rad: Float, radius: Int) -> Int = 160 + (Math.cos(rad) * radius.to_f).to_i!()

def corner_y(rad: Float, radius: Int) -> Int = 116 + (Math.sin(rad) * radius.to_f).to_i!()

def spin_demo() -> Void
  case Screen.mode("draw")
    ok(_) -> spin_loop()
    error(_) -> puts("no screen here")
  end
end

# Draw mode: `Screen.line`/`rect`/`text` draw on the firmware
# canvas and `Screen.present` shows the frame;
# `Screen.mode("text")` leaves the mode. This loop is the rough
# first performance measure of drawing from Agentica instead of
# from Rust.
def spin_loop() -> Void
  angle = 0.0
  for _ in 0..120
    x0 = corner_x(angle + 0.7853982, 78)
    y0 = corner_y(angle + 0.7853982, 78)
    x1 = corner_x(angle + 2.3561945, 78)
    y1 = corner_y(angle + 2.3561945, 78)
    x2 = corner_x(angle + 3.9269908, 78)
    y2 = corner_y(angle + 3.9269908, 78)
    x3 = corner_x(angle + 5.4977871, 78)
    y3 = corner_y(angle + 5.4977871, 78)
    # Cheap primitives on purpose (measured): thin lines instead of
    # the stroke-2 triangle primitive's bounding-box scan, a rect
    # instead of the filled circle, and only the label text (the
    # FPS counter is overlaid by the firmware in `present`).
    Screen.line(x0, y0, x1, y1, 2047, 1).unwrap!()
    Screen.line(x1, y1, x2, y2, 2047, 1).unwrap!()
    Screen.line(x2, y2, x3, y3, 2047, 1).unwrap!()
    Screen.line(x3, y3, x0, y0, 2047, 1).unwrap!()
    back = angle * -2.0
    tx0 = corner_x(back, 40)
    ty0 = corner_y(back, 40)
    tx1 = corner_x(back + 2.0943951, 40)
    ty1 = corner_y(back + 2.0943951, 40)
    tx2 = corner_x(back + 4.1887902, 40)
    ty2 = corner_y(back + 4.1887902, 40)
    Screen.line(tx0, ty0, tx1, ty1, 63455, 1).unwrap!()
    Screen.line(tx1, ty1, tx2, ty2, 63455, 1).unwrap!()
    Screen.line(tx2, ty2, tx0, ty0, 63455, 1).unwrap!()
    Screen.rect(155, 111, 10, 10, 65535).unwrap!()
    Screen.text(8, 222, 65504, "120 frames").unwrap!()
    Screen.present().unwrap!()
    angle = angle + 0.0872665
  end
  Screen.mode("text").unwrap!()
end

# The Screen module plays the firmware's embedded GIF: this
# loop owns the pacing (each frame's delay) and the exit (a
# negative delay means a key stopped the playback).
def gif_demo() -> Void
  case Screen.open()
    ok(clip) ->
      delay = Screen.next(clip).unwrap!()
      while delay >= 0
        Task.sleep(delay)
        delay = Screen.next(clip).unwrap!()
      end
      Screen.close(clip)
    error(_) -> puts("no gif here")
  end
end

def menu() -> Void
  puts("== AGENTICA MICRO HUB ==")
  puts("1 = badge info")
  puts("2 = echo test")
  puts("3 = spin demo")
  puts("4 = gif demo")
  puts("q = quit")
end

def main() -> Void
  menu()
  while true
    puts("> ")
    line = clean(IO.gets!())
    if line == "q"
      puts("bye")
      return
    else
      if line == "1"
        puts("Goatmire Badge")
        puts("Chip: ESP32-S3 240MHz")
        puts("Flash: 4 MB")
      else
        if line == "2"
          puts("type something:")
          puts("echo: #{clean(IO.gets!())}")
        else
          if line == "3"
            spin_demo()
            menu()
          else
            if line == "4"
              gif_demo()
              menu()
            else
              # An empty line is how the board hands back from the
              # spin demo (or a bare Enter): show the menu again.
              if line.length == 0
                menu()
              else
                puts("echo: #{line}")
              end
            end
          end
        end
      end
    end
  end
end
