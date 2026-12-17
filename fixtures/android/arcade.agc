# Four scenes that draw every frame with `Canvas`, to see and to measure what
# the VM can do: a pixel art shooter, a pixel fire, a 3D flame and a load that
# grows. The line on top has the frames per second, the time that the program
# takes for one frame and the shapes in it.
import {Canvas, Event} from "../../boards/android/canvas"

BAR = 56.0
BLACK = 0xFF05050C
WHITE = 0xFFFFFFFF
GREY = 0xFF9A9AB0
RED = 0xFFFB4D5C
YELLOW = 0xFFFACC15
SCENES = ["SHOOTER", "PIXEL FIRE", "3D FLAME", "LOAD"]

# A frame holds some 37,000 squares.
MAX_SQUARES = 10000

# The shooter is this many pixels wide on any screen.
COLUMNS = 72
FOE_WIDTH = 9
FOE_HEIGHT = 7
SHIP = [
  "....w....", "....w....", "...wcw...", "...wcw...", ".r.www.r.", ".rwwbwwr.", "wwwwbwwww", "wwbwwwbww", "w..b.b..w",
]
JELLY = ["...ggg...", ".ggggggg.", "gwwgggwwg", "gwkgggkwg", "ggggggggg", "g.g.g.g.g", ".g.g.g.g."]
JELLY_STEP = ["...ggg...", ".ggggggg.", "gwwgggwwg", "gwkgggkwg", "ggggggggg", ".g.g.g.g.", "g.g.g.g.g"]
EYES = ["..mmmmm..", ".mmmmmmm.", "mmwkmwkmm", "mmwwmwwmm", "mmmmmmmmm", ".m.mmm.m.", "m..m.m..m"]
EYES_STEP = ["..mmmmm..", ".mmmmmmm.", "mmkwmkwmm", "mmwwmwwmm", "mmmmmmmmm", ".m.mmm.m.", ".m.m.m.m."]
BUG = ["o..ooo..o", "oo.ooo.oo", ".ooooooo.", "ooykoykoo", "ooooooooo", ".ooooooo.", "..o...o.."]
BUG_STEP = ["...ooo...", "o..ooo..o", "ooooooooo", "ooykoykoo", "ooooooooo", ".ooooooo.", ".o.....o."]

# Each letter is five rows of three bits.
FONT = {
  "A": "25755", "B": "65656", "C": "34443", "D": "65556", "E": "74647", "F": "74644", "G": "34553", "H": "55755",
  "I": "72227", "J": "11152", "K": "55655", "L": "44447", "M": "57755", "N": "65555", "O": "25552", "P": "65644",
  "Q": "25563", "R": "65655", "S": "34216", "T": "72222", "U": "55557", "V": "55552", "W": "55775", "X": "55255",
  "Y": "55222", "Z": "71247", "0": "75557", "1": "26227", "2": "61247", "3": "61216", "4": "55711", "5": "74616",
  "6": "34757", "7": "71222", "8": "75757", "9": "75716",
}

struct Pace
  last: Int
  step: Float
  since: Int
  frames: Int
  busy: Int
  fps: Int
  # Tenths of a millisecond.
  cost: Int
end

# Pixels of one color side by side.
struct Run
  x: Float
  y: Float
  w: Float
  color: Int
end

# A spark goes up from the fire again and again.
struct Ember
  angle: Float
  far: Float
  speed: Float
  start: Float
  size: Float
end

# A ball on the screen, and how far it is.
struct Ball
  x: Float
  y: Float
  depth: Float
  radius: Float
  color: Int
end

# Looks at the middle of the flame from a little above, turned by `yaw`.
struct Camera
  cos: Float
  sin: Float
  x: Float
  y: Float
  scale: Float
end

# Squares that bounce: more of them while the screen keeps its rate.
struct Square
  x: Float
  y: Float
  vx: Float
  vy: Float
  color: Int
end

struct Dot
  x: Float
  y: Float
end

struct Bit
  x: Float
  y: Float
  vx: Float
  vy: Float
  life: Float
  color: Int
end

# `kind` is also its row; `dive` is above 0.0 when it has left it.
struct Foe
  kind: Int
  column: Int
  x: Float
  y: Float
  dive: Float
end

struct Art
  ship: List[Run]
  foes: List[List[Run]]
  steps: List[List[Run]]
end

# The shooter in its own pixels. `safe` is how long nothing hits the ship.
struct World
  rows: Float
  x: Float
  stars: List[Dot]
  foes: List[Foe]
  shots: List[Dot]
  bombs: List[Dot]
  bits: List[Bit]
  time: Float
  cool: Float
  safe: Float
  seed: Int
  score: Int
  wave: Int
  lives: Int
end

# ---- time

def new_pace() -> Pace
  now = Time.monotonic_ns()
  Pace(last: now, step: 0.016, since: now, frames: 0, busy: 0, fps: 0, cost: 0)
end

# Shows the frame. The work is the time since the last one was shown.
def show(pace: Pace, shapes: Int) -> Pace
  stats(pace, shapes)
  busy = pace.busy + Time.monotonic_ns() - pace.last
  Canvas.present()
  now = Time.monotonic_ns()
  span = now - pace.since
  frames = pace.frames + 1
  step = ((now - pace.last).to_f / 1000000000.0).clamp(0.001, 0.05)
  if span >= 500000000
    fps = (frames * 1000000000 + span / 2) / span
    Pace(last: now, step: step, since: now, frames: 0, busy: 0, fps: fps, cost: busy / frames / 100000)
  else
    pace.with(last: now, step: step, frames: frames, busy: busy)
  end
end

def stats(pace: Pace, shapes: Int) -> Void
  note = "#{pace.fps} fps   vm #{pace.cost.to_f / 10.0} ms   #{shapes} shapes"
  Canvas.text(Canvas.width() - 16.0, 35.0, 13.0, 1.0, GREY, note)
end

def back_arrow() -> Void
  Canvas.line(28.0, 22.0, 20.0, 30.0, 3.0, WHITE)
  Canvas.line(20.0, 30.0, 28.0, 38.0, 3.0, WHITE)
end

def leaves?(event: Event) -> Bool
  case event
    Event.Back -> true
    Event.Down(x, y) -> y < BAR and x < 96.0
    _ -> false
  end
end

# ---- numbers

# From 0 up to 2147483646, the same for the same seed: micro has no `Random`.
def noise(seed: Int) -> Int
  mixed = ((seed % 2147483647) * 48271 + 11) % 2147483647
  (mixed * (mixed % 65521 + 3)) % 2147483647
end

def chance(seed: Int) -> Float = (noise(seed) % 100000).to_f / 100000.0

def between(seed: Int, low: Float, high: Float) -> Float = low + chance(seed) * (high - low)

def mix(from: Int, to: Int, part: Float) -> Int
  red = blend(from / 0x10000, to / 0x10000, part)
  green = blend(from / 0x100, to / 0x100, part)
  0xFF000000 + red * 0x10000 + green * 0x100 + blend(from, to, part)
end

def blend(from: Int, to: Int, part: Float) -> Int
  low = (from % 256).to_f
  (low + ((to % 256).to_f - low) * part).to_i!()
end

def fade(color: Int, alpha: Float) -> Int = color % 0x1000000 + (alpha.clamp(0.0, 1.0) * 255.0).to_i!() * 0x1000000

# ---- pixels

def color_of(letter: String) -> Int
  case letter
    "w" -> 0xFFE8ECF8
    "c" -> 0xFF22D3EE
    "b" -> 0xFF4C6FFF
    "r" -> RED
    "g" -> 0xFF4ADE80
    "m" -> 0xFFE879F9
    "o" -> 0xFFFB923C
    "y" -> YELLOW
    "k" -> 0xFF14141F
    _ -> 0
  end
end

def sprite(rows: List[String]) -> List[Run]
  runs: List[Run] = []
  for y in 0...rows.size
    runs = runs + runs_of(rows[y].chars.map { |letter| color_of(letter) }, y)
  end
  runs
end

def runs_of(colors: List[Int], y: Int) -> List[Run]
  runs: List[Run] = []
  start = 0
  for x in 1..colors.size
    if x == colors.size or colors[x] != colors[start]
      if colors[start] != 0
        runs = runs.push(Run(x: start.to_f, y: y.to_f, w: (x - start).to_f, color: colors[start]))
      end
      start = x
    end
  end
  runs
end

# A little larger than its pixels, so no line shows between two of them.
def draw(runs: List[Run], x: Float, y: Float, size: Float) -> Int
  for run in runs
    Canvas.rect(x + run.x * size, y + run.y * size, run.w * size + 0.5, size + 0.5, 0.0, run.color)
  end
  runs.size
end

def label(text: String, color: Int) -> List[Run]
  runs: List[Run] = []
  letters = text.chars
  for index in 0...letters.size
    left = (index * 4).to_f
    for y in 0...5
      bits = FONT.get(letters[index], "00000").slice(y, 1).to_i!()
      cells = [((bits / 4) % 2) * color, ((bits / 2) % 2) * color, (bits % 2) * color]
      runs = runs + runs_of(cells, y).map { |run| run.with(x: run.x + left) }
    end
  end
  runs
end

def draw_label(text: String, y: Float, size: Float, color: Int) -> Int
  width = (text.length * 4 - 1).to_f * size
  draw(label(text, color), (Canvas.width() - width) / 2.0, y, size)
end

# ---- pixel fire

# The colors of the fire, from cold to hot; 0 draws nothing.
def fire_color(heat: Int) -> Int
  part = heat.to_f / 36.0
  return 0 if heat < 2
  return mix(0xFF1A0508, 0xFFB91C0C, part / 0.35) if part < 0.35
  return mix(0xFFB91C0C, 0xFFF9A11B, (part - 0.35) / 0.4) if part < 0.75
  mix(0xFFF9A11B, 0xFFFFFBE6, (part - 0.75) / 0.25)
end

# The bottom row is the source.
def new_fire(columns: Int, rows: Int) -> List[List[Int]]
  cold = (0...columns).map { |_| 0 }
  (1...rows).map { |_| cold }.push(cold.map { |_| 36 })
end

# Each cell takes the heat of one below it, moved by the wind and a bit colder.
def burn(fire: List[List[Int]], winds: List[Int], seed: Int, cooling: Int) -> List[List[Int]]
  last = fire.size - 1
  above = (0...last).map { |y| burn_row(fire[y + 1], winds, noise(seed + y) % 900, cooling) }
  # The source flickers, which makes tongues.
  start = noise(seed) % 900
  source = (0...fire[last].size).map { |x| (fire[last][x] + winds[start + x] - 5).clamp(14, 36) }
  above.push(source)
end

def burn_row(below: List[Int], winds: List[Int], start: Int, cooling: Int) -> List[Int]
  edge = below.size - 1
  (0..edge).map do |x|
    wind = winds[start + x]
    (below[(x + wind % 3 - 1).clamp(0, edge)] - (wind / 3) % cooling).clamp(0, 36)
  end
end

def new_winds() -> List[Int] = (0...1000).map { |index| noise(index + 7) % 12 }

def draw_fire(fire: List[List[Int]], colors: List[Int], bottom: Float, size: Float) -> Int
  top = bottom - fire.size.to_f * size
  shapes = 0
  for y in 0...fire.size
    shapes = shapes + draw(runs_of(fire[y].map { |heat| colors[heat] }, y), 0.0, top, size)
  end
  shapes
end

# A finger lights the cells around it.
def light(fire: List[List[Int]], column: Int, row: Int) -> List[List[Int]]
  for y in (row - 2).clamp(0, fire.size)...(row + 3).clamp(0, fire.size)
    cells = fire[y]
    for x in (column - 2).clamp(0, cells.size)...(column + 3).clamp(0, cells.size)
      cells = cells.set(x, 36)
    end
    fire = fire.set(y, cells)
  end
  fire
end

def fire_scene() -> Void
  columns = 36
  rows = 40
  size = Canvas.width() / columns.to_f
  top = Canvas.height() - rows.to_f * size
  fire = new_fire(columns, rows)
  colors = (0..36).map(&fire_color)
  winds = new_winds()
  seed = 1
  held = false
  column = 0
  row = 0
  pace = new_pace()
  while true
    event = Canvas.event()
    return if leaves?(event)
    case event
      Event.Down(x, y) ->
        held = true
        column = (x / size).to_i!()
        row = ((y - top) / size).to_i!()
      Event.Move(x, y) ->
        column = (x / size).to_i!()
        row = ((y - top) / size).to_i!()
      Event.Up(_, _) -> held = false
      Event.Idle ->
        seed = seed + 97
        if held
          fire = light(fire, column, row)
        end
        fire = burn(fire, winds, seed, 4)
        Canvas.clear(BLACK)
        shapes = draw_fire(fire, colors, Canvas.height(), size)
        back_arrow()
        pace = show(pace, shapes)
      _ -> next
    end
  end
end

# ---- 3D flame

def seen(camera: Camera, x: Float, y: Float, z: Float, radius: Float, color: Int) -> Ball
  side = x * camera.cos + z * camera.sin
  far = z * camera.cos - x * camera.sin
  depth = 4.2 + far - y * 0.15
  size = camera.scale / depth
  Ball(
    x: camera.x + side * size,
    y: camera.y - (y - far * 0.42) * size,
    depth: depth,
    radius: radius * size,
    color: color,
  )
end

def flame_color(age: Float) -> Int
  if age < 0.2
    fade(mix(0xFFFFFBE6, 0xFFFDD34D, age / 0.2), 0.75)
  elsif age < 0.6
    fade(mix(0xFFFDD34D, 0xFFF0531C, (age - 0.2) / 0.4), 0.6)
  else
    fade(mix(0xFFF0531C, 0xFF3A1218, (age - 0.6) / 0.4), (1.0 - age) * 1.4)
  end
end

def ember(camera: Camera, spark: Ember, time: Float) -> Ball
  turns = time * spark.speed + spark.start
  age = turns - turns.to_i!().to_f
  # The flame leaves the logs, gets wider and closes to a tip that sways.
  wide = spark.far * (0.35 + age * 1.6) * (1.0 - age)
  angle = spark.angle + age * 2.5
  sway = Math.sin(time * 2.3 + age * 4.0) * age * 0.22
  x = Math.cos(angle) * wide + sway
  z = Math.sin(angle) * wide + Math.cos(time * 1.7 + age * 3.0) * age * 0.16
  seen(camera, x, age * 2.3 - 0.75, z, spark.size * (1.05 - age), flame_color(age))
end

def draw_logs(camera: Camera) -> Int
  for index in 0...5
    angle = index.to_f * 1.2566
    out = seen(camera, Math.cos(angle) * 0.95, -0.95, Math.sin(angle) * 0.95, 0.1, 0)
    top = seen(camera, Math.cos(angle + 2.6) * 0.22, -0.55, Math.sin(angle + 2.6) * 0.22, 0.1, 0)
    Canvas.line(out.x, out.y, top.x, top.y, out.radius * 2.4, 0xFF4A2A18)
    Canvas.line(out.x, out.y - out.radius * 0.5, top.x, top.y, out.radius, 0xFF7A4526)
  end
  10
end

def draw_ground(camera: Camera, time: Float) -> Int
  for ring in 0...4
    far = 1.9 - ring.to_f * 0.4 + Math.sin(time * 9.0 + ring.to_f) * 0.03
    points: List[Float] = []
    for index in 0...20
      angle = index.to_f * 0.314159
      place = seen(camera, Math.cos(angle) * far, -1.0, Math.sin(angle) * far, 0.0, 0)
      points = points.push(place.x).push(place.y)
    end
    Canvas.polygon(points, 0x28F0631C)
  end
  4
end

def draw_stones(camera: Camera) -> Int
  stones = (0...14).map do |index|
    angle = index.to_f * 0.4488
    seen(
      camera,
      Math.cos(angle) * 1.25,
      -0.95,
      Math.sin(angle) * 1.25,
      0.15,
      mix(0xFF3A3A48, 0xFF6A5A58, chance(index)),
    )
  end

  for stone in stones.sort_by { |each| 0.0 - each.depth }
    Canvas.circle(stone.x, stone.y, stone.radius, stone.color)
  end
  stones.size
end

def new_embers(count: Int) -> List[Ember]
  (0...count).map do |index|
    seed = index * 10
    Ember(
      angle: chance(seed) * 6.2832,
      far: 0.15 + chance(seed + 1) * 0.55,
      speed: between(seed + 2, 0.45, 0.85),
      start: chance(seed + 3),
      size: between(seed + 4, 0.14, 0.34),
    )
  end
end

def flame_scene() -> Void
  embers = new_embers(220)
  time = 0.0
  yaw = 0.0
  spin = 0.4
  held = false
  last = 0.0
  pace = new_pace()
  while true
    event = Canvas.event()
    return if leaves?(event)
    case event
      Event.Down(x, _) ->
        held = true
        last = x
      Event.Move(x, _) ->
        yaw = yaw + (x - last) * 0.01
        spin = (x - last) * 0.3
        last = x
      Event.Up(_, _) -> held = false
      Event.Idle ->
        time = time + pace.step
        if not held
          yaw = yaw + spin * pace.step
          spin = spin + (0.4 - spin) * pace.step
        end
        camera = Camera(
          cos: Math.cos(yaw),
          sin: Math.sin(yaw),
          x: Canvas.width() / 2.0,
          y: Canvas.height() * 0.55,
          scale: Canvas.width() * 1.05,
        )

        Canvas.clear(BLACK)
        shapes = draw_ground(camera, time) + draw_stones(camera) + draw_logs(camera)
        balls = embers.map { |spark| ember(camera, spark, time) }.sort_by { |ball| 0.0 - ball.depth }
        for ball in balls
          Canvas.circle(ball.x, ball.y, ball.radius, ball.color)
        end
        back_arrow()
        pace = show(pace, shapes + balls.size)
      _ -> next
    end
  end
end

# ---- load

# No more than fit in MAX_SQUARES.
def new_squares(from: Int, wanted: Int) -> List[Square]
  count = wanted.clamp(0, MAX_SQUARES - from)
  colors = [RED, YELLOW, 0xFF22D3EE, 0xFF4ADE80, 0xFFE879F9, 0xFF818CF8]
  (from...(from + count)).map do |index|
    seed = index * 10
    Square(
      x: between(seed, 0.0, Canvas.width() - 8.0),
      y: between(seed + 1, BAR, Canvas.height() - 8.0),
      vx: between(seed + 2, -120.0, 120.0),
      vy: between(seed + 3, -120.0, 120.0),
      color: colors[index % colors.size],
    )
  end
end

def bounce(square: Square, step: Float, right: Float, bottom: Float) -> Square
  x = square.x + square.vx * step
  y = square.y + square.vy * step
  vx = square.vx
  vy = square.vy
  if x < 0.0 or x > right
    vx = 0.0 - vx
  end
  if y < BAR or y > bottom
    vy = 0.0 - vy
  end
  square.with(x: x.clamp(0.0, right), y: y.clamp(BAR, bottom), vx: vx, vy: vy)
end

def load_scene() -> Void
  squares = new_squares(0, 100)
  best = 0
  seen_at = 0
  pace = new_pace()
  while true
    event = Canvas.event()
    return if leaves?(event)
    case event
      Event.Down(_, _) -> squares = squares + new_squares(squares.size, 500)
      Event.Idle ->
        right = (Canvas.width() - 8.0).clamp(0.0, 10000.0)
        bottom = (Canvas.height() - 8.0).clamp(BAR, 10000.0)
        step = pace.step
        squares = squares.map { |square| bounce(square, step, right, bottom) }
        Canvas.clear(BLACK)
        for square in squares
          Canvas.rect(square.x, square.y, 8.0, 8.0, 0.0, square.color)
        end
        back_arrow()
        Canvas.text(
          Canvas.width() / 2.0,
          80.0,
          14.0,
          0.5,
          WHITE,
          "#{best} squares at 55 fps or more; tap for 500 more",
        )

        pace = show(pace, squares.size)
        if pace.since != seen_at and pace.fps > 0
          seen_at = pace.since
          if pace.fps >= 55
            best = squares.size
            squares = squares + new_squares(squares.size, 100)
          end
        end
      _ -> next
    end
  end
end

# ---- shooter

def new_art() -> Art
  Art(
    ship: sprite(SHIP),
    foes: [sprite(BUG), sprite(EYES), sprite(JELLY), sprite(JELLY)],
    steps: [sprite(BUG_STEP), sprite(EYES_STEP), sprite(JELLY_STEP), sprite(JELLY_STEP)],
  )
end

def new_world(rows: Float) -> World
  stars = (0...28).map { |index| Dot(x: between(index, 0.0, COLUMNS.to_f), y: between(index + 50, 0.0, rows)) }
  World(
    rows: rows,
    x: COLUMNS.to_f / 2.0,
    stars: stars,
    foes: new_foes(),
    shots: [],
    bombs: [],
    bits: [],
    time: 0.0,
    cool: 0.0,
    safe: 2.0,
    seed: Time.monotonic_ms() % 1000000,
    score: 0,
    wave: 1,
    lives: 3,
  )
end

def new_foes() -> List[Foe]
  (0...24).map do |index| Foe(kind: index / 6, column: index % 6, x: 0.0, y: -20.0, dive: 0.0) end
end

# One frame of the game. `aim` is where the finger wants the ship.
def advance(world: World, aim: Float, step: Float) -> World
  moved = world.with(
    time: world.time + step,
    seed: world.seed + 101,
    safe: (world.safe - step).clamp(0.0, 9.0),
    x: world.x + (aim - world.x) * (step * 14.0).clamp(0.0, 1.0),
    stars: world.stars.map { |star| fall(star, world.rows, step) },
    bits: world.bits.map { |bit| drift(bit, step) }.select { |bit| bit.life > 0.0 },
  )

  shoot(moved, step)
    |> move_foes(step)
    |> fire_back(step)
    |> hit_foes()
    |> hit_ship()
    |> next_wave()
end

def fall(star: Dot, rows: Float, step: Float) -> Dot
  y = star.y + (6.0 + (star.x.to_i!() % 3).to_f * 7.0) * step
  return star.with(y: 0.0) if y > rows
  star.with(y: y)
end

def drift(bit: Bit, step: Float) -> Bit
  bit.with(x: bit.x + bit.vx * step, y: bit.y + bit.vy * step, vy: bit.vy + 40.0 * step, life: bit.life - step)
end

def shoot(world: World, step: Float) -> World
  shots = world.shots.map { |shot| shot.with(y: shot.y - 110.0 * step) }.select { |shot| shot.y > 0.0 }
  cool = world.cool - step
  if cool <= 0.0
    cool = 0.22
    nose = world.rows - 22.0
    shots = shots.push(Dot(x: world.x - 3.0, y: nose)).push(Dot(x: world.x + 3.0, y: nose))
  end
  world.with(shots: shots, cool: cool)
end

# The foes sway in their rows; one that dives goes for the ship.
def move_foes(world: World, step: Float) -> World
  down = (world.time * 18.0 - 30.0).clamp(-40.0, 0.0) + world.time * 0.25
  sway = Math.sin(world.time * 1.1) * 5.0
  foes = world.foes.map do |foe|
    home_x = 6.0 + foe.column.to_f * 10.2 + sway
    home_y = 10.0 + foe.kind.to_f * 9.5 + down
    move_foe(foe, home_x, home_y, world, step)
  end

  world.with(foes: foes)
end

def move_foe(foe: Foe, home_x: Float, home_y: Float, world: World, step: Float) -> Foe
  return foe.with(x: home_x, y: home_y) if foe.dive <= 0.0
  return foe.with(x: home_x, y: home_y, dive: 0.0) if foe.y > world.rows
  side = ((world.x - 4.5 - foe.x) * 1.4).clamp(-26.0, 26.0) + Math.cos(foe.y * 0.15) * 22.0
  foe.with(x: foe.x + side * step, y: foe.y + (34.0 + world.wave.to_f * 4.0) * step)
end

# Now and then a foe drops a bomb or dives.
def fire_back(world: World, step: Float) -> World
  bombs = world.bombs.map { |bomb| bomb.with(y: bomb.y + 48.0 * step) }.select { |bomb| bomb.y < world.rows }
  foes = world.foes
  if foes.size > 0 and world.time > 2.0
    chosen = noise(world.seed) % foes.size
    foe = foes[chosen]
    if chance(world.seed + 1) < (0.5 + world.wave.to_f * 0.25) * step
      bombs = bombs.push(Dot(x: foe.x + 4.5, y: foe.y + 7.0))
    end
    if chance(world.seed + 2) < (0.25 + world.wave.to_f * 0.1) * step
      foes = foes.set(chosen, foe.with(dive: 1.0))
    end
  end
  world.with(bombs: bombs, foes: foes)
end

def over?(dot: Dot, x: Float, y: Float, w: Float, h: Float) -> Bool
  dot.x >= x and dot.x <= x + w and dot.y >= y and dot.y <= y + h
end

def hit?(foe: Foe, shots: List[Dot]) -> Bool
  shots.any? { |shot| over?(shot, foe.x, foe.y, FOE_WIDTH.to_f, FOE_HEIGHT.to_f) }
end

def hit_foes(world: World) -> World
  struck = world.foes.select { |foe| hit?(foe, world.shots) }
  return world if struck.empty?
  shots = world.shots.select { |shot| not struck.any? { |foe| hit?(foe, [shot]) } }
  bits = world.bits
  score = world.score
  for foe in struck
    bits = bits + blast(foe.x + 4.5, foe.y + 3.5, world.seed + foe.column + foe.kind * 6, 14)
    score = score + (4 - foe.kind) * 10
  end
  foes = world.foes.select { |foe| not struck.include?(foe) }
  world.with(shots: shots, foes: foes, bits: bits, score: score)
end

def blast(x: Float, y: Float, seed: Int, count: Int) -> List[Bit]
  colors = [YELLOW, 0xFFFB923C, RED, WHITE]
  (0...count).map do |index|
    start = seed * 64 + index * 4
    Bit(
      x: x,
      y: y,
      vx: between(start, -34.0, 34.0),
      vy: between(start + 1, -40.0, 20.0),
      life: between(start + 2, 0.3, 0.8),
      color: colors[index % 4],
    )
  end
end

def hit_ship(world: World) -> World
  return world if world.safe > 0.0
  left = world.x - 4.0
  top = world.rows - 19.0
  bombed = world.bombs.any? { |bomb| over?(bomb, left, top, 8.0, 8.0) }
  rammed = world.foes.any? { |foe| (foe.x + 4.5 - world.x).abs < 7.0 and (foe.y + 3.5 - top - 4.0).abs < 7.0 }
  return world if not bombed and not rammed
  bits = world.bits + blast(world.x, top + 4.0, world.seed, 40)
  world.with(lives: world.lives - 1, safe: 2.5, bombs: [], bits: bits)
end

def next_wave(world: World) -> World
  return world if world.foes.size > 0
  world.with(foes: new_foes(), wave: world.wave + 1, time: 0.0)
end

def draw_world(world: World, art: Art, size: Float) -> Int
  top = BAR
  shake = (world.safe - 2.2).clamp(0.0, 0.3) * Math.sin(world.time * 90.0) * 30.0
  shapes = world.stars.size + world.shots.size + world.bombs.size + world.bits.size
  for star in world.stars
    Canvas.rect(star.x * size, top + star.y * size, size * 0.6, size * 0.6, 0.0, GREY)
  end
  for bit in world.bits
    Canvas.rect(bit.x * size + shake, top + bit.y * size, size, size, 0.0, fade(bit.color, bit.life * 2.0))
  end
  for shot in world.shots
    Canvas.rect(shot.x * size, top + shot.y * size, size, size * 3.0, 0.0, 0xFF7DF3FF)
  end
  for bomb in world.bombs
    Canvas.rect(bomb.x * size, top + bomb.y * size, size * 1.5, size * 2.0, 0.0, RED)
  end
  sprites = art.foes
  if (world.time * 3.0).to_i!() % 2 == 0
    sprites = art.steps
  end
  for foe in world.foes
    shapes = shapes + draw(sprites[foe.kind], foe.x * size + shake, top + foe.y * size, size)
  end
  if world.lives > 0 and (world.safe <= 0.0 or (world.safe * 10.0).to_i!() % 2 == 0)
    shapes = shapes + draw_ship(world, art, size)
  end
  shapes
end

def draw_ship(world: World, art: Art, size: Float) -> Int
  x = (world.x - 4.5) * size
  y = BAR + (world.rows - 20.0) * size
  long = (noise(world.seed) % 4 + 2).to_f
  for side in [3.0, 5.0]
    Canvas.rect(x + side * size, y + 9.0 * size, size, long * size, 0.0, 0xFFFB923C)
    Canvas.rect(x + side * size, y + 9.0 * size, size, long * size * 0.5, 0.0, 0xFFFDE68A)
  end
  draw(art.ship, x, y, size) + 4
end

def shooter_scene() -> Void
  size = Canvas.width() / COLUMNS.to_f
  rows = (Canvas.height() - BAR) / size
  art = new_art()
  world = new_world(rows)
  aim = world.x
  ended = 0.0
  pace = new_pace()
  while true
    event = Canvas.event()
    return if leaves?(event)
    case event
      Event.Down(x, _) ->
        aim = (x / size).clamp(5.0, COLUMNS.to_f - 5.0)
        if world.lives == 0 and ended > 1.0
          world = new_world(rows)
          ended = 0.0
        end
      Event.Move(x, _) -> aim = (x / size).clamp(5.0, COLUMNS.to_f - 5.0)
      Event.Idle ->
        if world.lives > 0
          world = advance(world, aim, pace.step)
        else
          ended = ended + pace.step
          bits = world.bits.map { |bit| drift(bit, pace.step) }.select { |bit| bit.life > 0.0 }
          world = world.with(bits: bits)
        end
        Canvas.clear(BLACK)
        shapes = draw_world(world, art, size)
        shapes = shapes + draw(label("#{world.score}", WHITE), 48.0, 20.0, 4.0)
        for life in 0...world.lives
          Canvas.rect(118.0 + life.to_f * 12.0, 22.0, 8.0, 14.0, 0.0, RED)
        end
        if world.lives == 0
          shapes = shapes + draw_label("GAME OVER", Canvas.height() * 0.42, 9.0, RED)
          shapes = shapes + draw_label("TAP TO PLAY", Canvas.height() * 0.42 + 70.0, 5.0, WHITE)
        elsif world.time < 1.6
          shapes = shapes + draw_label("WAVE #{world.wave}", Canvas.height() * 0.5, 8.0, YELLOW)
        end
        back_arrow()
        pace = show(pace, shapes)
      _ -> next
    end
  end
end

# ---- menu

def row_top(index: Int) -> Float = Canvas.height() * 0.36 + index.to_f * 64.0

# The scene that was picked; -1 to leave.
def choose() -> Int
  columns = 36
  size = Canvas.width() / columns.to_f
  fire = new_fire(columns, 15)
  colors = (0..36).map(&fire_color)
  winds = new_winds()
  seed = 1
  title = label("ARCADE", YELLOW)
  under = label("ARCADE", RED)
  wide = (Canvas.width() - 23.0 * 13.0) / 2.0
  names = SCENES.map { |name| label(name, WHITE) }
  pace = new_pace()
  while true
    case Canvas.event()
      Event.Back -> return -1
      Event.Up(_, y) ->
        for index in 0...SCENES.size
          return index if y >= row_top(index) and y < row_top(index) + 54.0
        end
      Event.Idle ->
        seed = seed + 97
        fire = burn(fire, winds, seed, 5)
        Canvas.clear(BLACK)
        shapes = draw_fire(fire, colors, Canvas.height(), size)
        top = Canvas.height() * 0.15
        shapes = shapes + draw(under, wide + 4.0, top + 5.0, 13.0) + draw(title, wide, top, 13.0)
        for index in 0...names.size
          Canvas.rect(32.0, row_top(index), Canvas.width() - 64.0, 54.0, 0.0, 0xE01C1C2E)
          shapes = shapes + 1 + draw(names[index], 52.0, row_top(index) + 14.5, 5.0)
        end
        pace = show(pace, shapes)
      _ -> next
    end
  end
  -1
end

def main() -> Void
  while true
    case choose()
      0 -> shooter_scene()
      1 -> fire_scene()
      2 -> flame_scene()
      3 -> load_scene()
      _ -> return
    end
  end
end
