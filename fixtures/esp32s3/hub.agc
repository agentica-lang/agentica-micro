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
# `radius` from the panel centre (160, 116), drawn through the
# Screen module.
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
    break if Screen.key() != -1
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
    # instead of the filled circle, and only the label text.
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

# The Screen module plays the firmware's "demo" GIF: this
# loop owns the pacing (each frame's delay) and the exit (a
# negative delay means a key stopped the playback).
def gif_demo() -> Void
  case Screen.load_gif("demo")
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

def menu_text() -> Void
  puts("== AGENTICA MICRO HUB ==")
  puts("1 = badge info")
  puts("2 = echo test")
  puts("3 = spin demo")
  puts("4 = gif demo")
  puts("5 = quit")
  puts("q = quit")
end

# 12x12 pixel sprites (`X` in the row color, `.` transparent),
# drawn at twice size.
def info_icon() -> List[String]
  [
    "............",
    "...XXXXX....",
    "..XX....XX..",
    ".XX..XX..X..",
    ".X...XX..XX.",
    ".X........X.",
    ".X...XX...X.",
    ".X...XX..XX.",
    "..X..XX..X..",
    "..XXXXXXX...",
    "....XXXX....",
    "............",
  ]
end

def chat_icon() -> List[String]
  [
    "............",
    "............",
    "..XXXXXXXX..",
    ".XX......XX.",
    ".XXXXXXXXXX.",
    ".XX......XX.",
    ".XXXXXXX.XX.",
    "..XXXXXXXX..",
    "...XXX......",
    "...XX.......",
    "...X........",
    "............",
  ]
end

def play_icon() -> List[String]
  [
    "............",
    "............",
    "...X........",
    "...XXX......",
    "...XXXXX....",
    "...XXXXXX...",
    "...XXXXXX...",
    "...XXXXX....",
    "...XXX......",
    "...X........",
    "............",
    "............",
  ]
end

def image_icon() -> List[String]
  [
    "............",
    "............",
    ".XXXXXXXXXX.",
    ".X......X.X.",
    ".X......X.X.",
    ".X........X.",
    ".X..X.....X.",
    ".X.XXX..X.X.",
    ".XXXXXXXXXX.",
    ".XXXXXXXXXX.",
    "............",
    "............",
  ]
end

def draw_icon(x: Int, y: Int, color: Int, rows: List[String]) -> Void
  row_i = 0
  for row in rows
    col = 0
    for c in row.chars
      if c == "X"
        Screen.rect(x + col * 2, y + row_i * 2, 2, 2, color).unwrap!()
      end
      col = col + 1
    end
    row_i = row_i + 1
  end
end

# Power symbol for the quit row.
def power_icon() -> List[String]
  [
    ".....XX.....",
    ".....XX.....",
    "...XXXXXX...",
    "..XXXXXXXX..",
    "..XX.XX.XX..",
    "..XX.XX.XX..",
    "..XX.XX.XX..",
    "..XX.XX.XX..",
    "...XXXXXX...",
    "....XXXX....",
    "............",
    "............",
  ]
end

# The badge shield as pixel art (48x56): `L`/`R` the two red
# halves, `W` the white A, `.` transparent outside the shield.
def logo_rows() -> List[String]
  [
    "................................................",
    "................................................",
    "........................R.......................",
    "......................LLRRR.....................",
    ".....................LLLRRRR....................",
    "...................LLLLLRRRRRR..................",
    ".................LLLLLLLRRRRRRRR................",
    "...............LLLLLLLLLRRRRRRRRRR..............",
    "..............LLLLLLLLLLRRRRRRRRRRR.............",
    "............LLLLLLLLLLLLRRRRRRRRRRRRR...........",
    "..........LLLLLLLLLLLLLLRRRRRRRRRRRRRRR.........",
    "........LLLLLLLLLLLLLLLLRRRRRRRRRRRRRRRRR.......",
    ".......LLLLLLLLLLLLLLLLLRRRRRRRRRRRRRRRRRR......",
    ".....LLLLLLLLLLLLLLLWWWWWWWWWRRRRRRRRRRRRRRR....",
    ".....LLLLLLLLLLLLLLLWWWWWWWWWRRRRRRRRRRRRRRR....",
    ".....LLLLLLLLLLLLLLLWWWWWWWWWRRRRRRRRRRRRRRR....",
    ".....LLLLLLLLLLLLLLWWWWWWWWWWWRRRRRRRRRRRRRR....",
    ".....LLLLLLLLLLLLLLWWWWWWWWWWWRRRRRRRRRRRRRR....",
    ".....LLLLLLLLLLLLLLWWWWWWWWWWWRRRRRRRRRRRRRR....",
    ".....LLLLLLLLLLLLLLWWWWWWWWWWWRRRRRRRRRRRRRR....",
    ".....LLLLLLLLLLLLLWWWWWWWWWWWWWRRRRRRRRRRRRR....",
    ".....LLLLLLLLLLLLLWWWWWWRWWWWWWRRRRRRRRRRRRR....",
    ".....LLLLLLLLLLLLLWWWWWWRWWWWWWRRRRRRRRRRRRR....",
    ".....LLLLLLLLLLLLLWWWWWLRRWWWWWRRRRRRRRRRRRR....",
    ".....LLLLLLLLLLLLLWWWWWLRRWWWWWRRRRRRRRRRRRR....",
    ".....LLLLLLLLLLLLWWWWWLLRRRWWWWWRRRRRRRRRRRR....",
    ".....LLLLLLLLLLLLWWWWWLLRRRWWWWWRRRRRRRRRRRR....",
    ".....LLLLLLLLLLLLWWWWLLLRRRRWWWWRRRRRRRRRRRR....",
    ".....LLLLLLLLLLLLWWWWWWWWWWWWWWWRRRRRRRRRRRR....",
    ".....LLLLLLLLLLLWWWWWWWWWWWWWWWWWRRRRRRRRRRR....",
    ".....LLLLLLLLLLLWWWWWWWWWWWWWWWWWRRRRRRRRRRR....",
    ".....LLLLLLLLLLLWWWWWLLLRRRRWWWWWRRRRRRRRRRR....",
    ".....LLLLLLLLLLLWWWWWLLLRRRRWWWWWRRRRRRRRRRR....",
    ".....LLLLLLLLLLLWWWWWLLLRRRRWWWWWRRRRRRRRRRR....",
    ".....LLLLLLLLLLWWWWWWLLLRRRRWWWWWWRRRRRRRRRR....",
    ".....LLLLLLLLLLWWWWWWLLLRRRRWWWWWWRRRRRRRRRR....",
    ".....LLLLLLLLLLWWWWWLLLLRRRRRWWWWWRRRRRRRRRR....",
    ".....LLLLLLLLLLWWWWWLLLLRRRRRWWWWWRRRRRRRRRR....",
    "......LLLLLLLLWWWWWWLLLLRRRRRWWWWWWRRRRRRRR.....",
    ".......LLLLLLLWWWWWWLLLLRRRRRWWWWWWRRRRRRR......",
    ".........LLLLLWWWWWWLLLLRRRRRWWWWWWRRRRR........",
    "..........LLLLLLLLLLLLLLRRRRRRRRRRRRRRR.........",
    "...........LLLLLLLLLLLLLRRRRRRRRRRRRRR..........",
    "............LLLLLLLLLLLLRRRRRRRRRRRRR...........",
    ".............LLLLLLLLLLLRRRRRRRRRRRR............",
    "...............LLLLLLLLLRRRRRRRRRR..............",
    "................LLLLLLLLRRRRRRRRR...............",
    ".................LLLLLLLRRRRRRRR................",
    "..................LLLLLLRRRRRRR.................",
    "...................LLLLLRRRRRR..................",
    "....................LLLLRRRRR...................",
    "......................LLRRR.....................",
    ".......................LRR......................",
    "........................R.......................",
    "................................................",
    "................................................",
  ]
end

def logo_color(c: String) -> Int
  color = 0
  case c
    "L" -> color = 36868
    "R" -> color = 61607
    "W" -> color = 65503
    _ -> color = 0
  end
  color
end

# Draws the shield at (x, y), each pixel a scale-by-scale
# square, one rect per horizontal run of a color.
def draw_logo(x: Int, y: Int, scale: Int) -> Void
  row_i = 0
  for row in logo_rows()
    current = "."
    start = 0
    col = 0
    for c in row.chars
      if c != current
        if current != "."
          Screen.rect(
            x + start * scale,
            y + row_i * scale,
            (col - start) * scale,
            scale,
            logo_color(current),
          ).unwrap!()
        end
        current = c
        start = col
      end
      col = col + 1
    end
    if current != "."
      Screen.rect(x + start * scale, y + row_i * scale, (col - start) * scale, scale, logo_color(current)).unwrap!()
    end
    row_i = row_i + 1
  end
end

def menu_row(y: Int, accent: Int, icon: List[String], label: String, focused: Bool) -> Void
  if focused
    Screen.rect(10, y, 300, 30, accent).unwrap!()
    Screen.rect(10, y, 6, 30, 65535).unwrap!()
    draw_icon(24, y + 3, 0, icon)
    Screen.text(64, y + 19, 0, label).unwrap!()
  else
    Screen.rect(10, y, 300, 30, 6372).unwrap!()
    Screen.rect(10, y, 6, 30, accent).unwrap!()
    draw_icon(24, y + 3, accent, icon)
    Screen.text(64, y + 19, 65535, label).unwrap!()
  end
end

# Leaves draw mode if it is on; the result does not matter here.
def to_text() -> Void
  case Screen.mode("text")
    ok(_) -> return
    error(_) -> return
  end
end

# The menu as a drawn panel: colored rows with an icon each,
# the focused row lit in its accent color. Four entries per
# page; the page follows the focus, so moving past the last
# row of a page shows the next one. Draws and returns true
# where the module answers; false where it does not (the
# caller then runs the plain text menu).
def show_menu(focus: Int) -> Bool
  case Screen.mode("draw")
    ok(_) ->
      Screen.rect(0, 0, 320, 240, 0).unwrap!()
      Screen.text(16, 40, 65504, "AGENTICA MICRO HUB").unwrap!()
      Screen.rect(16, 47, 288, 2, 65504).unwrap!()
      page = focus / 4
      Screen.text(280, 40, 33808, "#{page + 1}/2").unwrap!()
      if page == 0
        menu_row(60, 2047, info_icon(), "badge info", focus == 0)
        menu_row(98, 2016, chat_icon(), "echo test", focus == 1)
        menu_row(136, 63455, play_icon(), "spin demo", focus == 2)
        menu_row(174, 65504, image_icon(), "gif demo", focus == 3)
      else
        menu_row(60, 61607, power_icon(), "quit", focus == 4)
      end
      Screen.text(16, 224, 33808, "up/down move, enter opens, q quits").unwrap!()
      Screen.present().unwrap!()
      true
    error(_) -> false
  end
end

# The next key byte: polls the keyboard, sleeping briefly
# between polls so the wait does not spin the VM.
def wait_key() -> Int
  k = Screen.key()
  while k < 0
    Task.sleep(10)
    k = Screen.key()
  end
  k
end

# Waits for a key, but at most `ms` milliseconds: polls the
# keyboard every 10 ms and gives up when the budget is spent.
def wait_key_timeout(ms: Int) -> Void
  waited = 0
  while waited < ms
    return if Screen.key() >= 0
    Task.sleep(10)
    waited = waited + 10
  end
end

# The loader screen shown at start: the shield over a split
# red bar and the name, for up to 5 seconds or one key press.
# Draws and returns true where the module answers; false
# where it does not (the caller then runs the plain text menu).
def splash() -> Bool
  case Screen.mode("draw")
    ok(_) ->
      Screen.rect(0, 0, 320, 240, 0).unwrap!()
      draw_logo(88, 4, 3)
      Screen.rect(88, 178, 72, 3, 36868).unwrap!()
      Screen.rect(160, 178, 72, 3, 61607).unwrap!()
      Screen.text(104, 202, 61607, "Agentica Micro").unwrap!()
      Screen.text(108, 224, 65504, "press any key").unwrap!()
      Screen.present().unwrap!()
      wait_key_timeout(5000)
      true
    error(_) -> false
  end
end

# One label/value line of the info page: a cyan tick, the
# label dim, the value bright.
def info_row(y: Int, label: String, value: String) -> Void
  Screen.rect(16, y - 12, 4, 18, 2047).unwrap!()
  Screen.text(28, y, 33808, label).unwrap!()
  Screen.text(120, y, 65535, value).unwrap!()
end

# The badge info as a drawn page: a cyan title bar with the
# info icon, the facts as label/value rows, and a wait for
# any key before the caller redraws the menu. Where the
# module does not answer, the old lines as text.
def info_page() -> Void
  case Screen.mode("draw")
    ok(_) ->
      Screen.rect(0, 0, 320, 240, 0).unwrap!()
      Screen.rect(0, 0, 320, 34, 2047).unwrap!()
      draw_icon(282, 5, 0, info_icon())
      Screen.text(16, 25, 0, "GOATMIRE BADGE").unwrap!()
      info_row(66, "CHIP", "ESP32-S3 240 MHz")
      info_row(94, "FLASH", "4 MB")
      info_row(122, "SCREEN", "ST7789 320x240")
      info_row(150, "RUNTIME", "agentica-micro")
      info_row(178, "KEYBOARD", "78 keys, arrows")
      Screen.rect(16, 196, 288, 2, 2047).unwrap!()
      Screen.text(52, 224, 65504, "press any key for hub").unwrap!()
      Screen.present().unwrap!()
      wait_key()
    error(_) ->
      puts("Goatmire Badge")
      puts("Chip: ESP32-S3 240MHz")
      puts("Flash: 4 MB")
  end
end

# Runs one menu entry by its index (0 info, 1 echo, 2 spin,
# 3 gif, 4 quit); the caller redraws the menu afterwards,
# except for quit, where the caller returns instead. The
# info page waits for a key, so there is time to read it
# before the menu comes back; the echo test loops until
# the line is `q`.
def activate(index: Int) -> Void
  case index
    0 -> info_page()
    1 ->
      to_text()
      text = ""
      while text != "q"
        puts("type something:")
        text = clean(IO.gets!())
        if text != "q"
          puts("echo: #{text}")
        end
      end
    2 -> spin_demo()
    3 -> gif_demo()
    _ ->
      to_text()
      puts("bye")
  end
end

# The drawn menu loop: the up/down arrows (key bytes 30/31)
# move the focus, and Tab/W/S/J/K do the same for want of
# looking down; Enter opens the focused row, digits jump
# straight there, q quits.
def keyed_menu(focus: Int) -> Void
  while true
    k = wait_key()
    case k
      31 -> focus = (focus + 1) % 5
      30 -> focus = (focus + 4) % 5
      9 -> focus = (focus + 1) % 5
      115 -> focus = (focus + 1) % 5
      106 -> focus = (focus + 1) % 5
      119 -> focus = (focus + 4) % 5
      107 -> focus = (focus + 4) % 5
      49 ->
        activate(0)
        focus = 0
      50 ->
        activate(1)
        focus = 1
      51 ->
        activate(2)
        focus = 2
      52 ->
        activate(3)
        focus = 3
      53 ->
        activate(4)
        return
      10 ->
        if focus == 4
          activate(4)
          return
        end
        activate(focus)
      113 ->
        to_text()
        puts("bye")
        return
      _ -> focus = (focus + 5) % 5
    end
    show_menu(focus)
  end
end

def main() -> Void
  if splash()
    if show_menu(0)
      keyed_menu(0)
    else
      text_menu()
    end
  else
    text_menu()
  end
end

# The plain text menu, for boards where `Screen.mode` fails:
# line input, the menu printed as text.
def text_menu() -> Void
  menu_text()
  while true
    puts("> ")
    line = clean(IO.gets!())
    case line
      "q" ->
        puts("bye")
        return
      "1" ->
        puts("Goatmire Badge")
        puts("Chip: ESP32-S3 240MHz")
        puts("Flash: 4 MB")
      "2" ->
        puts("type something:")
        echo_line = clean(IO.gets!())
        while echo_line != "q"
          puts("echo: #{echo_line}")
          puts("type something:")
          echo_line = clean(IO.gets!())
        end
      "3" -> spin_demo()
      "4" -> gif_demo()
      "5" ->
        puts("bye")
        return
      "" -> menu_text()
      _ -> puts("echo: #{line}")
    end
  end
end
