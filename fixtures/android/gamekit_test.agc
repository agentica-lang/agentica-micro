# Committed host test of the pure GameKit packages
# (agentica-lang/packages, `pkg/game-loop/game_loop` and friends):
# every check prints nothing when it passes and one `FAIL <name>` line
# when it does not, and `main` ends with `gamekit ok` only when all of
# them passed. `crates/tests/tests/gamekit.rs` runs this program on the
# VM with a fake host and asserts on that last line. Keep the two in
# step.
#
# Recompile with the pinned agentica:
#   agentica compile fixtures/android/gamekit_test.agc -o fixtures/android/gamekit_test.agcb

import GameLoop from "pkg/game-loop/game_loop"
import Camera2D from "pkg/camera-2d/camera2d"
import Collision from "pkg/collision-2d/collision"
import Animation from "pkg/animation/animation"
import Particles from "pkg/particles-2d/particles"
import TileMap from "pkg/tilemap/tilemap"

def check(name: String, good: Bool) -> Int
  if good
    0
  else
    puts("FAIL #{name}")
    1
  end
end

def approx(a: Float, b: Float) -> Bool
  d = a - b
  if d < 0.0
    d = 0.0 - d
  end
  d < 0.001
end

def hit_at(got: Optional[Float], want: Float) -> Bool
  case got
    some(t) -> approx(t, want)
    none -> false
  end
end

def missed(got: Optional[Float]) -> Bool
  case got
    some(_) -> false
    none -> true
  end
end

# Sums what `each` visits, through a channel the callback fills.
def sum_sizes(pool: Particles.Pool) -> Float
  sizes: Channel[Float] = Channel.new(1024)
  Particles.each(pool, ->(part) { _ = sizes.send(part.size, 0) })
  total = 0.0
  for _ in 0...Particles.alive_count(pool)
    total = total + sizes.recv(0).unwrap!
  end
  total
end

# Collects what `TileMap.each` visits, through a channel the callback fills.
def placed_tiles(map: TileMap.TileMap) -> List[Int]
  seen: Channel[Int] = Channel.new(1024)
  TileMap.each(map, 10.0, 20.0, ->(placed) { _ = seen.send(placed.tile, 0) })
  tiles: List[Int] = []
  for _ in 0...map.width * map.height
    tiles = tiles.push(seen.recv(0).unwrap_or(-99))
  end
  tiles.select { |tile| tile != -99 }
end

def placed_sum(map: TileMap.TileMap, visited: Int) -> Float
  seen: Channel[Float] = Channel.new(1024)
  TileMap.each(map, 10.0, 20.0, ->(placed) { _ = seen.send(placed.x + placed.y, 0) })
  total = 0.0
  for _ in 0...visited
    total = total + seen.recv(0).unwrap_or(-99.0)
  end
  total
end

def speeds_in(pool: Particles.Pool, low: Float, high: Float) -> Bool
  for part in Particles.alive(pool)
    speed2 = part.vx * part.vx + part.vy * part.vy
    return false if speed2 < low or speed2 > high
  end
  true
end

def main() -> Void
  failed = 0

  # ---- game_loop, with the clock injected
  loop = GameLoop.advance(GameLoop.Loop(last_ns: 0, since_ns: 0), 50000000)
  failed += check("loop steps at 50ms", GameLoop.steps_ready(loop) == 3)
  failed += check("loop alpha fraction", approx(GameLoop.between(0.0, 10.0, loop.alpha), 1.25))
  drained = GameLoop.stepped(loop)
  drained = GameLoop.stepped(drained)
  drained = GameLoop.stepped(drained)
  failed += check("loop stepped drains", GameLoop.steps_ready(drained) == 0)
  failed += check("loop alpha after drain", approx(drained.alpha, 0.125))
  capped = GameLoop.advance(GameLoop.Loop(last_ns: 0, since_ns: 0), 10000000000)
  failed += check("loop caps steps", GameLoop.steps_ready(capped) == 5)
  windowed = GameLoop.advance(GameLoop.Loop(last_ns: 0, since_ns: 0), 500000000)
  failed += check("loop fps window", windowed.fps == 2)
  paused = GameLoop.pause(loop)
  failed += check("loop paused grants none", GameLoop.steps_ready(GameLoop.advance(paused, 900000000)) == 0)
  resumed = GameLoop.resume_at(paused, 1000000000)
  failed += check("loop resume_at one step", GameLoop.steps_ready(GameLoop.advance(resumed, 1016000000)) == 1)
  failed += check("between clamps", approx(GameLoop.between(2.0, 4.0, 2.0), 4.0))
  clamped_loop = GameLoop.new_loop(fixed: 0.0, max_steps: 0, max_frame: -1.0)
  failed += check(
    "new_loop clamps its settings",
    approx(clamped_loop.fixed, 0.016) and
    clamped_loop.max_steps == 1 and
    clamped_loop.max_frame == 0.0 and
    GameLoop.steps_ready(clamped_loop) >= 0,
  )

  neg_half = GameLoop.Loop(acc: -0.008, last_ns: 0, since_ns: 0)
  failed += check("loop negative acc grants no steps", GameLoop.steps_ready(neg_half) == 0)
  failed += check("loop negative acc alpha clamps", approx(GameLoop.advance(neg_half, 0).alpha, 0.0))

  neg_more = GameLoop.Loop(acc: -0.05, last_ns: 0, since_ns: 0)
  failed += check("loop deeper negative acc grants no steps", GameLoop.steps_ready(neg_more) == 0)
  failed += check(
    "loop deeper negative acc alpha clamps",
    approx(GameLoop.advance(neg_more, 0).alpha, 0.0),
  )

  # ---- camera2d
  cam = Camera2D.pan_to(Camera2D.new_camera(400.0, 800.0), 10.0, 20.0)
  cam = Camera2D.zoomed(cam, 2.0)
  back = Camera2D.to_world(cam, 246.0, 346.0)
  failed += check("camera round trip", approx(back.x, 33.0) and approx(back.y, -7.0))
  failed += check("camera zoom clamps", approx(Camera2D.zoomed(cam, 100.0).zoom, 8.0))
  view = Camera2D.visible(cam)
  failed += check(
    "camera visible rect",
    approx(view.x, -90.0) and approx(view.y, -180.0) and approx(view.w, 200.0) and approx(view.h, 400.0),
  )

  followed = Camera2D.follow(Camera2D.new_camera(400.0, 800.0), 100.0, -50.0, 2.0, 0.25)
  failed += check("camera follow exponential", approx(followed.x, 39.347) and approx(followed.y, -19.673))
  whole = Camera2D.follow(Camera2D.new_camera(400.0, 800.0), 100.0, -50.0, 2.0, 0.5)
  halves = Camera2D.follow(Camera2D.new_camera(400.0, 800.0), 100.0, -50.0, 2.0, 0.25)
  halves = Camera2D.follow(halves, 100.0, -50.0, 2.0, 0.25)
  failed += check("camera follow step-size independent", approx(whole.x, halves.x) and approx(whole.y, halves.y))
  clamped = Camera2D.clamp_to(Camera2D.new_camera(400.0, 800.0), 0.0, 0.0, 1000.0, 1000.0)
  failed += check("camera clamp_to edges", approx(clamped.x, 200.0) and approx(clamped.y, 400.0))
  centered = Camera2D.clamp_to(Camera2D.new_camera(400.0, 800.0), 0.0, 0.0, 100.0, 100.0)
  failed += check("camera clamp_to small world", approx(centered.x, 50.0) and approx(centered.y, 50.0))
  small = Camera2D.new_camera(100.0, 100.0)
  failed += check("camera circle past corner misses", not Camera2D.visible_circle?(small, 70.0, 70.0, 25.0))
  failed += check("camera circle past corner reaches", Camera2D.visible_circle?(small, 70.0, 70.0, 30.0))
  shrunk = Camera2D.resized(cam, -400.0, 800.0)
  failed += check(
    "camera resized clamps a negative side",
    shrunk.view_w == 0.0 and shrunk.view_h == 800.0 and not Camera2D.visible_circle?(shrunk, 30.0, 20.0, 5.0),
  )

  inverted = Camera2D.Camera2D(min_zoom: 4.0, max_zoom: 2.0, view_w: 100.0, view_h: 100.0)
  failed += check(
    "camera zoomed reads an inverted range swapped",
    approx(Camera2D.zoomed(inverted, 3.0).zoom, 3.0) and approx(Camera2D.zoomed(inverted, 100.0).zoom, 4.0),
  )

  dead_range = Camera2D.Camera2D(min_zoom: -4.0, max_zoom: -2.0, view_w: 100.0, view_h: 100.0)
  failed += check(
    "camera zoomed falls back from a dead range",
    approx(Camera2D.zoomed(dead_range, 3.0).zoom, 3.0) and approx(Camera2D.zoomed(dead_range, 100.0).zoom, 8.0),
  )

  panned = Camera2D.pan_by(Camera2D.new_camera(400.0, 800.0), 5.0, -3.0)
  failed += check("camera pan_by moves the center", approx(panned.x, 5.0) and approx(panned.y, -3.0))
  zoom_factor = Camera2D.zoom_by(cam, 2.0)
  failed += check("camera zoom_by multiplies", approx(zoom_factor.zoom, 4.0))

  # ---- collision: overlaps, segment, raycast
  box = Collision.Box(x: 10.0, y: 10.0, w: 20.0, h: 20.0)
  failed += check("boxes touching", Collision.boxes?(box, Collision.Box(x: 30.0, y: 10.0, w: 5.0, h: 5.0)))
  failed += check("boxes apart", not Collision.boxes?(box, Collision.Box(x: 31.0, y: 10.0, w: 5.0, h: 5.0)))
  failed += check(
    "circles touching",
    Collision.circles?(Collision.circle_at(0.0, 0.0, 5.0), Collision.circle_at(10.0, 0.0, 5.0)),
  )

  failed += check(
    "circle box hit",
    Collision.circle_box?(Collision.circle_at(0.0, 0.0, 5.0), Collision.box_at(6.0, 0.0, 4.0, 4.0)),
  )

  failed += check(
    "circle box miss",
    not Collision.circle_box?(Collision.circle_at(0.0, 0.0, 5.0), Collision.box_at(30.0, 0.0, 4.0, 4.0)),
  )

  failed += check("point in box edge", Collision.point_in_box?(10.0, 20.0, box))
  failed += check("box center", approx(Collision.center_x(box), 20.0) and approx(Collision.center_y(box), 20.0))
  failed += check(
    "point in circle",
    Collision.point_in_circle?(3.0, 4.0, Collision.circle_at(0.0, 0.0, 5.0)) and
    not Collision.point_in_circle?(6.0, 0.0, Collision.circle_at(0.0, 0.0, 5.0)),
  )

  failed += check("box circle reversed", Collision.box_circle?(box, Collision.circle_at(35.0, 20.0, 6.0)))
  failed += check("distance 3-4-5", approx(Collision.dist(0.0, 0.0, 3.0, 4.0), 5.0))
  nearest = Collision.closest_on_segment(0.0, 0.0, 10.0, 0.0, 5.0, 5.0)
  past_end = Collision.closest_on_segment(0.0, 0.0, 10.0, 0.0, 20.0, 3.0)
  failed += check(
    "closest on segment",
    approx(nearest[0], 5.0) and approx(nearest[1], 0.0) and approx(past_end[0], 10.0) and approx(past_end[1], 0.0),
  )

  failed += check(
    "segment hits circle",
    Collision.segment_circle?(-10.0, 0.0, 10.0, 0.0, Collision.circle_at(0.0, 3.0, 4.0)),
  )

  failed += check(
    "segment misses circle",
    not Collision.segment_circle?(-10.0, 0.0, 10.0, 0.0, Collision.circle_at(0.0, 5.0, 4.0)),
  )

  failed += check(
    "segment endpoint touch",
    Collision.segment_circle?(0.0, 0.0, 4.0, 0.0, Collision.circle_at(8.0, 0.0, 4.0)),
  )

  failed += check("ray hits face", hit_at(Collision.ray_box(0.0, 20.0, 1.0, 0.0, box), 10.0))
  failed += check("ray misses", missed(Collision.ray_box(-10.0, 0.0, 1.0, 0.0, box)))
  failed += check("ray from inside is none", missed(Collision.ray_box(15.0, 15.0, 1.0, 0.0, box)))
  failed += check("ray from border is none", missed(Collision.ray_box(10.0, 20.0, 1.0, 0.0, box)))
  failed += check("ray hits corner parameter", hit_at(Collision.ray_box(0.0, 0.0, 1.0, 1.0, box), 10.0))
  failed += check("ray parallel misses", missed(Collision.ray_box(0.0, 5.0, 1.0, 0.0, box)))
  flat = Collision.Box(x: 10.0, y: 10.0, w: -20.0, h: -5.0)
  near_flat = Collision.closest_in_box(0.0, 0.0, flat)
  failed += check(
    "negative sides read as zero",
    approx(near_flat[0], 10.0) and
    approx(near_flat[1], 10.0) and
    hit_at(Collision.ray_box(0.0, 10.0, 1.0, 0.0, flat), 10.0),
  )

  # ---- collision: grid filter
  grid = Collision.insert_box(Collision.new_grid(32.0), 7, Collision.box_at(0.0, 0.0, 10.0, 10.0))
  near = Collision.near_circle(grid, Collision.circle_at(0.0, 0.0, 4.0))
  failed += check("grid dedups ids", near.size == 1 and near[0] == 7)
  failed += check("grid far is empty", Collision.near_circle(grid, Collision.circle_at(500.0, 500.0, 4.0)).size == 0)
  neg = Collision.insert(Collision.new_grid(32.0), 3, -40.0, -50.0)
  failed += check("grid negative coords", Collision.near_circle(neg, Collision.circle_at(-40.0, -50.0, 4.0)).size == 1)
  failed += check("grid clear", Collision.clear_grid(neg).entries.size == 0)
  circled = Collision.insert_circle(Collision.new_grid(64.0), 7, Collision.circle_at(70.0, 0.0, 30.0))
  found = Collision.near_circle(circled, Collision.circle_at(35.0, 0.0, 10.0))
  failed += check("grid circle found off-center", found.size == 1 and found[0] == 7)
  ghost = Collision.insert_circle(Collision.new_grid(16.0), 1, Collision.circle_at(0.0, 0.0, -30.0))
  far_miss = Collision.near_circle(ghost, Collision.circle_at(35.0, 0.0, 10.0))
  far_overlap = Collision.circles?(Collision.circle_at(35.0, 0.0, 10.0), Collision.circle_at(0.0, 0.0, -30.0))
  failed += check("negative radius: grid and overlap agree far", far_miss.size == 0 and not far_overlap)
  center_hit = Collision.near_circle(ghost, Collision.circle_at(0.0, 0.0, 5.0))
  failed += check(
    "negative radius: grid and overlap agree at center",
    center_hit.size == 1 and Collision.point_in_circle?(0.0, 0.0, Collision.circle_at(0.0, 0.0, -30.0)),
  )

  # ---- animation: clips in the three modes
  loop_player = Animation.advance(
    Animation.new_player(Animation.Clip(frames: 4, fps: 10.0, play: Animation.Play.Loop)),
    0.05,
  )

  failed += check("loop clip stays", loop_player.frame == 0 and not loop_player.entered)
  loop_player = Animation.advance(loop_player, 0.06)
  failed += check("loop clip enters frame 1", loop_player.frame == 1 and loop_player.entered)
  cycle = Animation.advance(Animation.new_player(Animation.Clip(frames: 4, fps: 10.0, play: Animation.Play.Loop)), 0.4)
  failed += check("loop clip exact cycle enters", cycle.frame == 0 and cycle.entered)
  once = Animation.advance(Animation.new_player(Animation.Clip(frames: 4, fps: 10.0, play: Animation.Play.Once)), 0.35)
  failed += check("once clip not done yet", once.frame == 3 and not once.done)
  once = Animation.advance(once, 0.1)
  failed += check("once clip rests done", once.frame == 3 and once.done and once.entered)
  once = Animation.advance(once, 0.1)
  failed += check("once clip stays entered only once", once.frame == 3 and once.done and not once.entered)
  single = Animation.advance(
    Animation.new_player(Animation.Clip(frames: 1, fps: 10.0, play: Animation.Play.Once)),
    0.1,
  )

  failed += check("once single frame done", single.frame == 0 and single.done)
  loop_single = Animation.advance(
    Animation.new_player(Animation.Clip(frames: 1, fps: 10.0, play: Animation.Play.Loop)),
    0.5,
  )

  ping_single = Animation.advance(
    Animation.new_player(Animation.Clip(frames: 1, fps: 10.0, play: Animation.Play.PingPong)),
    0.5,
  )

  failed += check(
    "single frame loop and pingpong never done",
    loop_single.frame == 0 and not loop_single.done and ping_single.frame == 0 and not ping_single.done,
  )

  stalled = Animation.advance(
    Animation.new_player(Animation.Clip(frames: 4, fps: 0.0, play: Animation.Play.Once)),
    1.0,
  )

  failed += check(
    "once at zero fps never advances or finishes",
    stalled.frame == 0 and not stalled.done and stalled.time == 0.0,
  )

  played_once = Animation.new_player(Animation.Clip(frames: 4, fps: 10.0, play: Animation.Play.Once))
  restored = Animation.restart(Animation.advance(played_once, 0.5))

  failed += check(
    "restart returns to the first frame",
    restored.frame == 0 and restored.time == 0.0 and not restored.entered and not restored.done,
  )

  ping = Animation.new_player(Animation.Clip(frames: 3, fps: 10.0, play: Animation.Play.PingPong))
  ping = Animation.advance(ping, 0.15)
  at1 = ping.frame == 1
  ping = Animation.advance(ping, 0.1)
  at2 = ping.frame == 2
  ping = Animation.advance(ping, 0.1)
  back1 = ping.frame == 1
  ping = Animation.advance(ping, 0.1)
  back0 = ping.frame == 0 and not ping.done
  failed += check("pingpong walks and returns", at1 and at2 and back1 and back0)
  span_cycle = Animation.advance(
    Animation.new_player(Animation.Clip(frames: 3, fps: 10.0, play: Animation.Play.PingPong)),
    0.4,
  )

  failed += check("pingpong exact span enters", span_cycle.frame == 0 and span_cycle.entered)

  # ---- animation: atlas source slicing
  cell = Animation.source(5, 2, 10.0, 20.0)
  failed += check(
    "source slices the atlas",
    approx(cell.x, 10.0) and approx(cell.y, 40.0) and approx(cell.w, 10.0) and approx(cell.h, 20.0),
  )

  origin = Animation.source(-3, 2, 10.0, 20.0)
  failed += check("source clamps a negative index", approx(origin.x, 0.0) and approx(origin.y, 0.0))

  # ---- animation: easing and tweens
  failed += check(
    "ease endpoints smooth",
    approx(Animation.ease(Animation.Ease.Smooth, 0.0), 0.0) and
    approx(Animation.ease(Animation.Ease.Smooth, 1.0), 1.0),
  )

  failed += check(
    "ease endpoints outcubic",
    approx(Animation.ease(Animation.Ease.OutCubic, 0.0), 0.0) and
    approx(Animation.ease(Animation.Ease.OutCubic, 1.0), 1.0),
  )

  failed += check(
    "ease endpoints inout",
    approx(Animation.ease(Animation.Ease.InOut, 0.0), 0.0) and approx(Animation.ease(Animation.Ease.InOut, 1.0), 1.0),
  )

  failed += check(
    "ease midpoints",
    approx(Animation.ease(Animation.Ease.Smooth, 0.5), 0.5) and
    approx(Animation.ease(Animation.Ease.OutCubic, 0.5), 0.875) and
    approx(Animation.ease(Animation.Ease.InOut, 0.5), 0.5) and
    approx(Animation.ease(Animation.Ease.InOut, 0.25), 0.0625),
  )

  instant = Animation.new_tween(2.0, 9.0, 0.0)
  failed += check(
    "tween of no duration is at its end",
    approx(Animation.value(instant), 9.0) and Animation.done?(instant),
  )

  tween = Animation.new_tween(2.0, 10.0, 2.0, Animation.Ease.Linear)
  failed += check("tween at start", approx(Animation.value(tween), 2.0))
  tween = Animation.advance_tween(tween, 1.0)
  failed += check("tween halfway", approx(Animation.value(tween), 6.0) and not Animation.done?(tween))
  tween = Animation.advance_tween(tween, 1.0)
  failed += check("tween at end", approx(Animation.value(tween), 10.0) and Animation.done?(tween))
  tween = Animation.advance_tween(tween, 5.0)
  failed += check("tween past end stays", approx(Animation.value(tween), 10.0))
  ended = Animation.advance_tween(Animation.new_tween(0.0, 1.0, 1.0), 1.0)
  rewound = Animation.advance_tween(ended, -5.0)
  failed += check("tween negative step stands still", Animation.done?(rewound))
  still = Animation.advance(
    Animation.new_player(Animation.Clip(frames: 4, fps: 10.0, play: Animation.Play.Loop)),
    -1.0,
  )

  failed += check("clip negative step stands still", still.frame == 0 and still.time == 0.0)

  # ---- particles: pool, owed, cap, reuse, drag, seeds
  failed += check(
    "pool zero stays zero",
    Particles.burst(Particles.new_pool(0), 0.0, 0.0, 5, Particles.embers(0.0, 0.0), 1).parts.size == 0,
  )

  steady = Particles.Emitter(
    x: 0.0,
    y: 0.0,
    rate: 10.0,
    life: 5.0,
    life_spread: 0.0,
    speed: 10.0,
    speed_spread: 0.0,
    spread: 0.0,
  )

  made = Particles.emit(Particles.new_pool(50), steady, 0.25, 7)
  failed += check("emit spawns whole sparks", Particles.alive_count(made.pool) == 2 and approx(made.emitter.owed, 0.5))
  made = Particles.emit(made.pool, made.emitter, 0.25, 8)
  failed += check("emit spends the owed", Particles.alive_count(made.pool) == 5 and approx(made.emitter.owed, 0.0))
  undone = Particles.emit(Particles.new_pool(10), steady, -1.0, 12)
  failed += check(
    "emit negative dt spawns nothing",
    Particles.alive_count(undone.pool) == 0 and undone.emitter.owed == 0.0,
  )

  backwards = Particles.emit(Particles.new_pool(10), steady.with(rate: -5.0), 1.0, 13)
  failed += check(
    "emit negative rate spawns nothing",
    Particles.alive_count(backwards.pool) == 0 and backwards.emitter.owed == 0.0,
  )

  capped_pool = Particles.emit(Particles.new_pool(2), steady.with(rate: 1000.0), 1.0, 9)
  failed += check(
    "emit caps at free slots and owed at capacity",
    Particles.alive_count(capped_pool.pool) == 2 and approx(capped_pool.emitter.owed, 2.0),
  )

  crowded = Particles.burst(Particles.new_pool(2), 0.0, 0.0, 2, Particles.sparks(0.0, 0.0, 111), 3)
  crowded = Particles.burst(crowded, 0.0, 0.0, 3, Particles.sparks(0.0, 0.0, 222), 4)
  all_second = true
  for part in Particles.alive(crowded)
    if part.color != 222
      all_second = false
    end
  end
  failed += check(
    "burst rotation replaces both slots",
    crowded.parts.size == 2 and Particles.alive_count(crowded) == 2 and all_second,
  )

  short = Particles.Emitter(x: 0.0, y: 0.0, life: 0.3, life_spread: 0.0, speed: 10.0, speed_spread: 0.0, spread: 0.0)
  fading = Particles.burst(Particles.new_pool(10), 0.0, 0.0, 3, short, 5)
  fading = Particles.update(Particles.update(fading, 0.2), 0.2)
  failed += check("pool drains past life", Particles.alive_count(fading) == 0)
  failed += check("pool negative step resurrects none", Particles.alive_count(Particles.update(fading, -10.0)) == 0)
  straight = Particles.Emitter(
    x: 0.0,
    y: 0.0,
    angle: 0.0,
    spread: 0.0,
    speed: 100.0,
    speed_spread: 0.0,
    life: 100.0,
    life_spread: 0.0,
  )

  burst_one = Particles.burst(Particles.new_pool(5), 0.0, 0.0, 1, straight, 11)
  dragged = Particles.update(burst_one, 1.0, 0.0, 0.25)
  failed += check("drag keeps a quarter per second", approx(Particles.alive(dragged)[0].vx, 25.0))
  burst_pull = Particles.burst(Particles.new_pool(5), 0.0, 0.0, 1, straight, 14)
  pulled = Particles.update(burst_pull, 1.0, 30.0, 1.0)
  failed += check("gravity grows vy", approx(Particles.alive(pulled)[0].vy, 30.0))
  sized = Particles.Emitter(
    x: 0.0,
    y: 0.0,
    life: 5.0,
    life_spread: 0.0,
    speed: 10.0,
    speed_spread: 0.0,
    spread: 0.0,
    size: 10.0,
    size_spread: 0.0,
  )

  visited = Particles.burst(Particles.new_pool(10), 0.0, 0.0, 4, sized, 15)
  failed += check(
    "each visits every live spark",
    Particles.alive_count(visited) == 4 and approx(sum_sizes(visited), 40.0),
  )

  aimed = Particles.Emitter(
    x: 0.0,
    y: 0.0,
    speed: 100.0,
    speed_spread: 10.0,
    spread: 3.1416,
    life: 5.0,
    life_spread: 0.0,
  )

  seeded = Particles.burst(Particles.new_pool(50), 0.0, 0.0, 12, aimed, -99999)
  failed += check(
    "negative seed stays in range",
    Particles.alive_count(seeded) == 12 and speeds_in(seeded, 8100.0, 12100.0),
  )

  # ---- tilemap: grid, atlas rects, drawing through a callback
  blank = TileMap.new_map(3, 2, 16.0, 8.0, 5)
  failed += check(
    "tilemap fill and reads",
    TileMap.tile_at(blank, 2, 1) == 5 and TileMap.tile_at(blank, 0, 0) == 5,
  )
  failed += check(
    "tilemap reads outside are empty",
    TileMap.tile_at(blank, -1, 0) == -1
      and TileMap.tile_at(blank, 3, 0) == -1
      and TileMap.tile_at(blank, 0, 2) == -1
      and TileMap.tile_at(blank, 0, -1) == -1,
  )
  one = TileMap.with_tile(blank, 1, 0, 9)
  failed += check(
    "tilemap set keeps the old map",
    TileMap.tile_at(one, 1, 0) == 9 and TileMap.tile_at(blank, 1, 0) == 5,
  )
  failed += check(
    "tilemap set outside changes nothing",
    TileMap.tile_at(TileMap.with_tile(blank, 3, 0, 9), 2, 0) == 5
      and TileMap.with_tile(blank, -1, 0, 9).tiles == blank.tiles,
  )
  from = TileMap.from_tiles(3, 2, 16.0, 8.0, [1, 2])
  padded = TileMap.from_tiles(2, 1, 16.0, 8.0, [7, 8, 9])
  failed += check(
    "tilemap from_tiles pads and cuts",
    TileMap.tile_at(from, 0, 0) == 1
      and TileMap.tile_at(from, 2, 1) == -1
      and from.tiles.size == 6
      and padded.tiles.size == 2
      and TileMap.tile_at(padded, 1, 0) == 8,
  )
  rect = TileMap.atlas_rect(5, 4, 16, 16)
  failed += check(
    "tilemap atlas rect reads across then down",
    rect.x == 16 and rect.y == 16 and rect.w == 16 and rect.h == 16
      and TileMap.atlas_rect(0, 4, 16, 16).x == 0
      and TileMap.atlas_rect(3, 4, 16, 16).x == 48,
  )
  failed += check(
    "tilemap atlas rect of no tile is empty",
    TileMap.atlas_rect(-1, 4, 16, 16).w == 0 and TileMap.atlas_rect(5, 0, 16, 16).y == 80,
  )
  drawn = TileMap.from_tiles(3, 2, 16.0, 8.0, [1, -1, 3, 4, 5, -1])
  failed += check(
    "tilemap each visits filled cells in row order",
    placed_tiles(drawn) == [1, 3, 4, 5],
  )
  failed += check(
    "tilemap each places by cell from the origin",
    approx(placed_sum(drawn, 4), 184.0),
  )
  failed += check(
    "tilemap degenerate sizes stay empty",
    TileMap.new_map(0, 0, 16.0, 16.0).tiles.size == 0
      and TileMap.tile_at(TileMap.new_map(-2, 3, 16.0, 16.0, 7), 0, 0) == -1
      and placed_tiles(TileMap.new_map(2, 2, 16.0, 16.0)).size == 0,
  )

  if failed > 0
    puts("#{failed} failures")
  else
    puts("gamekit ok")
  end
end
