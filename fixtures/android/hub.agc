import {Canvas, Event} from "../../boards/android/canvas"
import {AndroidCanvas as Android} from "pkg/canvas-android/canvas"
import Storybook from "storybook"
import Cores from "link"

BACKGROUND = 0xFF0E0E14
PANEL = 0xFF1C1C26
WHITE = 0xFFFFFFFF
GREY = 0xFF8E8E9E
DARK_RED = 0xFF940127
RED = 0xFFF3143E
LOGO_WHITE = 0xFFFAFAFA
PALETTE = [0xFF22D3EE, 0xFF4ADE80, 0xFFE879F9, 0xFFFACC15, 0xFFFB7185, 0xFF818CF8, 0xFF60A5FA, 0xFF38BDF8]
ITEMS = ["3D cube", "Fireworks", "Bouncing balls", "Balls (Vulkan)", "Finger paint", "Widgets", "Network", "About", "Cores"]
HINTS = [
  "drag to turn it",
  "tap the sky",
  "tap to add more",
  "same balls, on Vulkan",
  "draw with a finger",
  "look at each one",
  "send an HTTP request",
  "what is running here",
  "run on more than one VM",
]
HEADER = 64.0
GRAVITY = 900.0

# The logo of Agentica, in the pixels of its 512 x 512 image.
LOGO_TOP = 40.0
LOGO_HEIGHT = 438.0
LOGO_MIDDLE = 256.0
LOGO_BOX = [256.0, 40.0, 470.0, 83.0, 470.0, 456.0, 256.0, 478.0, 42.0, 456.0, 42.0, 83.0]
LOGO_RIGHT = [256.0, 40.0, 470.0, 83.0, 470.0, 456.0, 256.0, 478.0]
LOGO_LETTER = [
  217.0, 114.0, 296.0, 114.0, 425.0, 395.0, 353.0, 395.0, 324.0, 329.0, 188.0, 329.0, 159.0, 395.0, 87.0, 395.0,
]
LOGO_HOLE = [256.0, 183.0, 304.0, 285.0, 208.0, 285.0]
LOGO_HOLE_RIGHT = [256.0, 183.0, 304.0, 285.0, 256.0, 285.0]

struct Point
  x: Float
  y: Float
  z: Float
end

struct Face
  corners: List[Int]
  color: Int
end

struct Spark
  x: Float
  y: Float
  vx: Float
  vy: Float
  life: Float
  color: Int
end

struct Ball
  x: Float
  y: Float
  vx: Float
  vy: Float
  radius: Float
  color: Int
end

struct Stroke
  x1: Float
  y1: Float
  x2: Float
  y2: Float
  color: Int
end

# A finger painting: its id, and where that finger was last seen.
struct Finger
  id: Int
  x: Float
  y: Float
end

# Time between frames, and the frames per second of the last half second.
struct Pace
  last: Int
  step: Float
  since: Int
  frames: Int
  fps: Int
end

def new_pace() -> Pace
  now = Time.monotonic_ms()
  Pace(last: now, step: 0.016, since: now, frames: 0, fps: 0)
end

def tick(pace: Pace) -> Pace
  now = Time.monotonic_ms()
  step = (now - pace.last).clamp(1, 50).to_f / 1000.0
  span = now - pace.since
  if span >= 500
    Pace(last: now, step: step, since: now, frames: 1, fps: (pace.frames * 1000) / span)
  else
    pace.with(last: now, step: step, frames: pace.frames + 1)
  end
end

def fade(color: Int, alpha: Float) -> Int = color % 0x1000000 + (alpha.clamp(0.0, 1.0) * 255.0).to_i!() * 0x1000000

def shade(color: Int, light: Float) -> Int
  red = scaled((color / 0x10000) % 256, light)
  green = scaled((color / 0x100) % 256, light)
  blue = scaled(color % 256, light)
  0xFF000000 + red * 0x10000 + green * 0x100 + blue
end

def scaled(part: Int, light: Float) -> Int = (part.to_f * light).to_i!().clamp(0, 255)

# From 0.0 up to 1.0, mixed from the clock: micro has no `Random`.
def chance() -> Float
  mixed = ((Time.monotonic_ns() % 1000003) * 48271) % 2147483647
  mixed.to_f / 2147483647.0
end

def pick_color() -> Int = PALETTE[(chance() * PALETTE.size.to_f).to_i!()]

def between(low: Float, high: Float) -> Float = low + chance() * (high - low)

# The bar over every demo; a tap on it goes back to the menu.
def header(title: String, note: String) -> Void
  Canvas.rect(0.0, 0.0, Canvas.width(), HEADER, 0.0, PANEL)
  Canvas.line(28.0, 24.0, 20.0, 32.0, 3.0, WHITE)
  Canvas.line(20.0, 32.0, 28.0, 40.0, 3.0, WHITE)
  Canvas.text(44.0, 39.0, 20.0, 0.0, WHITE, title)
  Canvas.text(Canvas.width() - 16.0, 38.0, 14.0, 1.0, GREY, note)
end

def leaves?(event: Event) -> Bool
  case event
    Event.Back -> true
    Event.Down(_, _, y) -> y < HEADER
    _ -> false
  end
end

# ---- menu

def logo(cx: Float, top: Float, height: Float) -> Void
  s = height / LOGO_HEIGHT
  left = cx - LOGO_MIDDLE * s
  above = top - LOGO_TOP * s
  logo_part(LOGO_BOX, left, above, s, DARK_RED)
  logo_part(LOGO_RIGHT, left, above, s, RED)
  logo_part(LOGO_LETTER, left, above, s, LOGO_WHITE)
  logo_part(LOGO_HOLE, left, above, s, DARK_RED)
  logo_part(LOGO_HOLE_RIGHT, left, above, s, RED)
end

def logo_part(pixels: List[Float], left: Float, above: Float, s: Float, color: Int) -> Void
  points = pixels.each_slice(2).flat_map { |pair| [left + pair[0] * s, above + pair[1] * s] }
  Canvas.polygon(points, color)
end

# The menu is 854 high; a lower screen shrinks it, so the last row is there.
# With 9 rows the pitch shrinks (at most 78) so every row stays inside it.
def menu_scale() -> Float = (Canvas.height() / 854.0).clamp(0.0, 1.0)

def row_pitch() -> Float = ((854.0 - 220.0) / ITEMS.size.to_f).clamp(1.0, 78.0)

def row_height() -> Float = (row_pitch() - 12.0) * menu_scale()

def row_top(index: Int) -> Float = (220.0 + index.to_f * row_pitch()) * menu_scale()

def icon(index: Int, x: Float, y: Float, s: Float, color: Int) -> Void
  case index
    0 ->
      Canvas.polygon([x, y - 13.0 * s, x + 12.0 * s, y - 6.0 * s, x, y + 1.0 * s, x - 12.0 * s, y - 6.0 * s], color)
      Canvas.polygon(
        [x - 12.0 * s, y - 4.0 * s, x - 1.0 * s, y + 3.0 * s, x - 1.0 * s, y + 15.0 * s, x - 12.0 * s, y + 8.0 * s],
        shade(color, 0.7),
      )

      Canvas.polygon(
        [x + 12.0 * s, y - 4.0 * s, x + 1.0 * s, y + 3.0 * s, x + 1.0 * s, y + 15.0 * s, x + 12.0 * s, y + 8.0 * s],
        shade(color, 0.5),
      )
    1 ->
      for ray in 0...8
        angle = ray.to_f * 0.7853982
        dx = Math.cos(angle)
        dy = Math.sin(angle)
        Canvas.line(x + dx * 5.0 * s, y + dy * 5.0 * s, x + dx * 13.0 * s, y + dy * 13.0 * s, 3.0 * s, color)
      end
    2 ->
      Canvas.circle(x - 6.0 * s, y + 4.0 * s, 8.0 * s, color)
      Canvas.circle(x + 8.0 * s, y - 6.0 * s, 6.0 * s, shade(color, 0.7))
    3 ->
      Canvas.circle(x, y, 10.0 * s, color)
      Canvas.circle(x - 3.0 * s, y - 3.5 * s, 3.5 * s, 0x90FFFFFF)
    4 ->
      Canvas.line(x - 11.0 * s, y + 8.0 * s, x - 3.0 * s, y - 8.0 * s, 4.0 * s, color)
      Canvas.line(x - 3.0 * s, y - 8.0 * s, x + 3.0 * s, y + 8.0 * s, 4.0 * s, color)
      Canvas.line(x + 3.0 * s, y + 8.0 * s, x + 11.0 * s, y - 8.0 * s, 4.0 * s, color)
    5 ->
      Canvas.rect(x - 13.0 * s, y - 7.0 * s, 26.0 * s, 15.0 * s, 7.5 * s, color)
      Canvas.circle(x + 5.5 * s, y + 0.5 * s, 5.0 * s, PANEL)
    _ ->
      Canvas.circle(x, y - 10.0 * s, 3.0 * s, color)
      Canvas.line(x, y - 1.0 * s, x, y + 11.0 * s, 5.0 * s, color)
  end
end

def draw_menu(pressed: Int, time: Float) -> Void
  w = Canvas.width()
  s = menu_scale()
  k = s * row_pitch() / 78.0
  Canvas.clear(BACKGROUND)
  Canvas.circle(w / 2.0, 84.0 * s, (74.0 + Math.sin(time * 2.0) * 5.0) * s, 0x30F01538)
  logo(w / 2.0, 34.0 * s, 100.0 * s)
  Canvas.text(w / 2.0, 180.0 * s, 26.0 * s, 0.5, WHITE, "Agentica Micro")
  for index in 0...ITEMS.size
    color = PALETTE[index % PALETTE.size]
    slide = (1.0 - ((time - index.to_f * 0.08) / 0.35).clamp(0.0, 1.0)) * w
    x = 16.0 + slide
    y = row_top(index)
    Canvas.rect(x, y, w - 32.0, row_height(), 14.0 * s, row_color(index == pressed))
    Canvas.rect(x, y + 14.0 * k, 4.0, 38.0 * k, 2.0, color)
    icon(index, x + 36.0, y + 32.0 * k, s, color)
    Canvas.text(x + 68.0, y + 29.0 * k, 18.0 * s, 0.0, WHITE, ITEMS[index])
    Canvas.text(x + 68.0, y + 49.0 * k, 13.0 * s, 0.0, GREY, HINTS[index])
  end
  Canvas.present()
end

def row_color(pressed: Bool) -> Int
  return 0xFF34344A if pressed
  PANEL
end

def row_at(y: Float) -> Int
  for index in 0...ITEMS.size
    top = row_top(index)
    return index if y >= top and y < top + row_height()
  end
  -1
end

# The row the user taps, or -1 to leave the app.
def choose() -> Int
  started = Time.monotonic_ms()
  pressed = -1
  while true
    event = Canvas.event()
    case event
      Event.Down(_, _, y) -> pressed = row_at(y)
      Event.Move(_, _, y) ->
        if row_at(y) != pressed
          pressed = -1
        end
      Event.Up(_, _, y) ->
        return pressed if pressed >= 0 and row_at(y) == pressed
        pressed = -1
      Event.Back -> return -1
      Event.Idle -> draw_menu(pressed, (Time.monotonic_ms() - started).to_f / 1000.0)
      _ -> next
    end
  end
  -1
end

# ---- 3D cube

def turn(p: Point, yaw: Float, pitch: Float) -> Point
  x = p.x * Math.cos(yaw) + p.z * Math.sin(yaw)
  z = p.z * Math.cos(yaw) - p.x * Math.sin(yaw)
  y = p.y * Math.cos(pitch) - z * Math.sin(pitch)
  Point(x: x, y: y, z: z * Math.cos(pitch) + p.y * Math.sin(pitch))
end

def cube_corners() -> List[Point]
  [-1.0, 1.0].flat_map do |x| [-1.0, 1.0].flat_map do |y| [-1.0, 1.0].map do |z| Point(x: x, y: y, z: z) end end end
end

def draw_face(face: Face, corners: List[Point]) -> Void
  cx = Canvas.width() / 2.0
  cy = (Canvas.height() + HEADER) / 2.0
  size = (Canvas.height() - HEADER).clamp(0.0, Canvas.width()) * 0.95
  flat: List[Float] = []
  for index in face.corners
    p = corners[index]
    depth = p.z + 4.0
    flat = flat.push(cx + (p.x * size) / depth).push(cy + (p.y * size) / depth)
  end
  # Seen from the front the corners turn one way, from behind the other.
  ax = flat[2] - flat[0]
  ay = flat[3] - flat[1]
  bx = flat[4] - flat[0]
  by = flat[5] - flat[1]
  area = ay * bx - ax * by
  return if area <= 0.0
  light = 0.35 + 0.65 * (area / (size * size * 0.42)).clamp(0.0, 1.0)
  Canvas.polygon(flat, shade(face.color, light))
end

def cube_demo() -> Void
  faces = [
    Face(corners: [0, 1, 3, 2], color: PALETTE[0]),
    Face(corners: [4, 6, 7, 5], color: PALETTE[1]),
    Face(corners: [0, 4, 5, 1], color: PALETTE[2]),
    Face(corners: [2, 3, 7, 6], color: PALETTE[3]),
    Face(corners: [0, 2, 6, 4], color: PALETTE[4]),
    Face(corners: [1, 5, 7, 3], color: PALETTE[5]),
  ]

  corners = cube_corners()
  yaw = 0.6
  pitch = 0.5
  spin_x = 0.9
  spin_y = 0.5
  held = false
  last_x = 0.0
  last_y = 0.0
  moved = 0
  pace = new_pace()
  while true
    event = Canvas.event()
    return if leaves?(event)
    case event
      Event.Down(_, x, y) ->
        held = true
        last_x = x
        last_y = y
        spin_x = 0.0
        spin_y = 0.0
      Event.Move(_, x, y) ->
        yaw = yaw - (x - last_x) * 0.01
        pitch = pitch + (y - last_y) * 0.01
        spin_x = (last_x - x) * 0.4
        spin_y = (y - last_y) * 0.4
        last_x = x
        last_y = y
        moved = Time.monotonic_ms()
      Event.Up(_, _, _) ->
        held = false
        # A finger that rested before it lifted leaves the cube still.
        if Time.monotonic_ms() - moved > 100
          spin_x = 0.0
          spin_y = 0.0
        end
      _ ->
        pace = tick(pace)
        if not held
          yaw = yaw + spin_x * pace.step
          pitch = pitch + spin_y * pace.step
        end
        turned = corners.map { |p| turn(p, yaw, pitch) }
        Canvas.clear(BACKGROUND)
        for face in faces
          draw_face(face, turned)
        end
        header("3D cube", "#{pace.fps} fps")
        Canvas.present()
    end
  end
end

# ---- fireworks

def burst(x: Float, y: Float) -> List[Spark]
  color = pick_color()
  (0...36).map do |index|
    angle = index.to_f * 0.1745329
    speed = between(60.0, 260.0)
    Spark(x: x, y: y, vx: Math.cos(angle) * speed, vy: Math.sin(angle) * speed, life: between(0.8, 1.5), color: color)
  end
end

def fly(spark: Spark, step: Float) -> Spark
  spark.with(
    x: spark.x + spark.vx * step,
    y: spark.y + spark.vy * step,
    vx: spark.vx * (1.0 - step),
    vy: spark.vy * (1.0 - step) + 180.0 * step,
    life: spark.life - step,
  )
end

def fireworks_demo() -> Void
  sparks: List[Spark] = []
  wait = 0.2
  pace = new_pace()
  while true
    event = Canvas.event()
    return if leaves?(event)
    case event
      Event.Down(_, x, y) ->
        sparks = sparks + burst(x, y)
        wait = 2.0
      Event.Idle ->
        pace = tick(pace)
        step = pace.step
        wait = wait - step
        if wait <= 0.0
          sparks = sparks + burst(between(60.0, Canvas.width() - 60.0), between(140.0, Canvas.height() * 0.6))
          wait = between(0.5, 1.1)
        end
        sparks = sparks.map { |spark| fly(spark, step) }.select { |spark| spark.life > 0.0 }
        Canvas.clear(0xFF05050C)
        for spark in sparks
          color = fade(spark.color, spark.life)
          Canvas.line(spark.x, spark.y, spark.x - spark.vx * 0.06, spark.y - spark.vy * 0.06, 3.0, color)
        end
        header("Fireworks", "#{sparks.size} sparks  #{pace.fps} fps")
        Canvas.present()
      _ -> next
    end
  end
end

# ---- bouncing balls

def new_ball(x: Float, y: Float) -> Ball
  Ball(
    x: x,
    y: y,
    vx: between(-260.0, 260.0),
    vy: between(-420.0, 0.0),
    radius: between(12.0, 30.0),
    color: pick_color(),
  )
end

def bounce(ball: Ball, step: Float, w: Float, h: Float) -> Ball
  vx = ball.vx
  vy = ball.vy + GRAVITY * step
  x = ball.x + vx * step
  y = ball.y + vy * step
  r = ball.radius
  if x < r or x > w - r
    vx = vx * -0.95
    # A ball wider than the screen stays at its left edge.
    x = x.clamp(r, r + (w - 2.0 * r).clamp(0.0, w))
  end
  if y > h - r
    y = h - r
    # A floor that keeps throwing them up, so they never rest.
    vy = -between(0.75, 1.05) * Math.sqrt(2.0 * GRAVITY * h * 0.45)
  end
  ball.with(x: x, y: y, vx: vx, vy: vy)
end

def balls_demo() -> Void
  balls_run(false)
end

# The spike case: the same simulation and the same words (clear, ball,
# highlight) as balls_demo, presented by Vulkan when it answers true.
# When it does not, the Canvas demo above is the fallback, unchanged.
def balls_vulkan_demo() -> Void
  return balls_demo() if not Android.vulkan(true)
  balls_run(true)
end

def balls_run(gpu: Bool) -> Void
  balls = (0...8).map do |_| new_ball(between(40.0, Canvas.width() - 40.0), between(100.0, Canvas.height() / 2.0)) end
  pace = new_pace()
  while true
    event = Canvas.event()
    if leaves?(event)
      if gpu
        Android.vulkan(false)
      end
      return
    end
    case event
      Event.Down(_, x, y) -> balls = (balls + [new_ball(x, y), new_ball(x, y), new_ball(x, y)]).reverse.take(80).reverse
      Event.Idle ->
        pace = tick(pace)
        step = pace.step
        w = Canvas.width()
        h = Canvas.height()
        balls = balls.map { |ball| bounce(ball, step, w, h) }
        Canvas.clear(BACKGROUND)
        for ball in balls
          Canvas.circle(ball.x, ball.y, ball.radius, ball.color)
          Canvas.circle(ball.x - ball.radius * 0.3, ball.y - ball.radius * 0.35, ball.radius * 0.25, 0x90FFFFFF)
        end
        title = "Bouncing balls"
        if gpu
          title = "Balls (Vulkan)"
        end
        header(title, "#{balls.size} balls  #{pace.fps} fps")
        Canvas.present()
      _ -> next
    end
  end
end

# ---- finger paint

def swatch_x(index: Int) -> Float = (Canvas.width() * (index.to_f + 0.5)) / 7.0

def draw_paint(strokes: List[Stroke], color: Int) -> Void
  y = Canvas.height() - 40.0
  Canvas.clear(0xFFF7F5EF)
  for s in strokes
    Canvas.line(s.x1, s.y1, s.x2, s.y2, 9.0, s.color)
  end
  Canvas.rect(0.0, y - 36.0, Canvas.width(), 76.0, 0.0, PANEL)
  for index in 0...PALETTE.size
    if PALETTE[index] == color
      Canvas.circle(swatch_x(index), y, 21.0, WHITE)
    end
    Canvas.circle(swatch_x(index), y, 17.0, PALETTE[index])
  end
  Canvas.text(swatch_x(6), y + 5.0, 14.0, 0.5, WHITE, "clear")
  header("Finger paint", "#{strokes.size} strokes")
  Canvas.present()
end

# Past 4000 the oldest strokes go: a frame holds about 37,000 lines.
def add_stroke(strokes: List[Stroke], stroke: Stroke) -> List[Stroke]
  return strokes.drop(500).push(stroke) if strokes.size >= 4000
  strokes.push(stroke)
end

def paint_demo() -> Void
  strokes: List[Stroke] = []
  color = PALETTE[2]
  touches: List[Finger] = []
  changed = true
  width = 0.0
  height = 0.0
  while true
    event = Canvas.event()
    return if leaves?(event) and touches.size == 0
    case event
      Event.Down(id, x, y) ->
        # In the header a down starts nothing while a finger paints (with none down, the
        # guard above already left): no point is marked and no touch is tracked for it.
        if y >= HEADER
          changed = true
          if y > Canvas.height() - 76.0
            slot = ((x * 7.0) / Canvas.width()).to_i!().clamp(0, 6)
            if slot == 6
              strokes = []
            else
              color = PALETTE[slot]
            end
          else
            touches = touches.push(Finger(id: id, x: x, y: y))
            strokes = add_stroke(strokes, Stroke(x1: x, y1: y, x2: x, y2: y, color: color))
          end
        end
      Event.Move(id, x, y) ->
        # Each finger paints from where that finger was, never from another one's point.
        moving: List[Finger] = []
        for touch in touches
          if touch.id == id
            changed = true
            strokes = add_stroke(strokes, Stroke(x1: touch.x, y1: touch.y, x2: x, y2: y, color: color))
            moving = moving.push(Finger(id: id, x: x, y: y))
          else
            moving = moving.push(touch)
          end
        end
        touches = moving
      Event.Up(id, _, _) ->
        lifted: List[Finger] = []
        for touch in touches
          if touch.id != id
            lifted = lifted.push(touch)
          end
        end
        touches = lifted
      Event.Back -> return
      Event.Idle ->
        if changed or Canvas.width() != width or Canvas.height() != height
          changed = false
          width = Canvas.width()
          height = Canvas.height()
          draw_paint(strokes, color)
        else
          Task.sleep(10)
        end
      _ -> next
    end
  end
end

# ---- network

def head(socket: TCP.Socket) -> Result[String]
  try TCP.send(socket, "HEAD / HTTP/1.1\r\nHost: example.com\r\nConnection: close\r\n\r\n", 5000)
  TCP.read_line(socket, 5000)
end

def request() -> Result[String]
  tls = try TLS.client_context(TLS.ClientOptions(alpn: ["http/1.1"]))
  socket = try TLS.connect("example.com", 443, tls, 5000)
  reply = head(socket)
  TCP.close(socket)
  reply
end

def network_page() -> Void
  text = ""
  elapsed = ""
  pressed = false
  while true
    Canvas.clear(BACKGROUND)
    header("Network", elapsed)
    Canvas.rect(16.0, 84.0, Canvas.width() - 32.0, 54.0, 10.0, PANEL)
    Canvas.text(32.0, 118.0, 16.0, 0.0, WHITE, "Connect to example.com:443 (TLS)")
    Canvas.text(16.0, 174.0, 14.0, 0.0, WHITE, text)
    Canvas.present()
    Canvas.wait(1000)
    event = Canvas.event()
    return if leaves?(event)
    case event
      Event.Down(_, _, y) -> pressed = y >= 84.0 and y <= 138.0
      Event.Up(_, _, y) ->
        if pressed and y >= 84.0 and y <= 138.0
          started = Time.monotonic_ms()
          answer = request()
          elapsed = "#{Time.monotonic_ms() - started} ms"
          text = case answer
            ok(line) -> line
            error(e) -> e.message.split("\n")[0]
          end
        end
        pressed = false
      _ -> next
    end
  end
end

# ---- about

def about_page() -> Void
  while true
    event = Canvas.event()
    return if leaves?(event)
    if event == Event.Idle
      draw_about()
    end
  end
end

# The page is 400 high under the header, and shrinks on a lower screen.
def draw_about() -> Void
  middle = Canvas.width() / 2.0
  s = ((Canvas.height() - HEADER) / 400.0).clamp(0.0, 1.0)
  lines = [
    "A bytecode VM written in Rust runs this app.",
    "Menu, physics and 3D are Agentica code:",
    "the Java side only draws shapes and",
    "reads the touch screen.",
    "",
    "Screen: #{Canvas.width().round} x #{Canvas.height().round} dp",
  ]

  Canvas.clear(BACKGROUND)
  logo(middle, HEADER + 46.0 * s, 150.0 * s)
  lines.each_with_index do |line, index|
    Canvas.text(middle, HEADER + (256.0 + index.to_f * 26.0) * s, 16.0 * s, 0.5, WHITE, line)
  end

  header("About", "agentica-micro")
  Canvas.present()
end

def main() -> Void
  return if Cores.child_worker()
  while true
    case choose()
      0 -> cube_demo()
      1 -> fireworks_demo()
      2 -> balls_demo()
      3 -> balls_vulkan_demo()
      4 -> paint_demo()
      5 -> Storybook.open()
      6 -> network_page()
      7 -> about_page()
      8 -> Cores.open()
      _ -> return
    end
  end
end
