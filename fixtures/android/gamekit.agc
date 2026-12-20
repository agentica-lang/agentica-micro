# A tower-defense slice on the pure GameKit packages of
# agentica-lang/packages (`pkg/game-loop/game_loop` and friends):
# a fixed-step loop with render interpolation, a pan/zoom camera, an
# animated enemy sprite, a particle pool fed by an ember emitter, and
# collision between the tower's range circle and the enemy box. All the
# Canvas glue lives here; the libraries import no Canvas type.
#
# Drag to pan the camera. The tower fires when the enemy enters its
# range. Top left leaves, top right pauses.
#
# Recompile with the pinned agentica:
#   agentica compile fixtures/android/gamekit.agc -o fixtures/android/gamekit.agcb

import {Canvas, Event} from "../../boards/android/canvas"
import GameLoop from "pkg/game-loop/game_loop"
import Camera2D from "pkg/camera-2d/camera2d"
import Collision from "pkg/collision-2d/collision"
import Animation from "pkg/animation/animation"
import Particles from "pkg/particles-2d/particles"

BAR = 56.0
BLACK = 0xFF0B0F14
WHITE = 0xFFFFFFFF
GREY = 0xFF9A9AB0
FLOOR = 0xFF16202B
GRID = 0xFF22303F
RANGE_COLOR = 0x2F4ADE80
ENEMY_W = 18.0
ENEMY_H = 14.0
ENEMY_Y = -24.0
ENEMY_SPEED = 16.0
TOWER_X = -36.0
TOWER_Y = 26.0
TOWER_RANGE = 92.0

# Two steps of the enemy, as pixel rows.
FOE_A = ["...rrrr...", ".rgrrrgrr.", "grrrrrrrrg", "gwwrrrrwwg", "grrkkkkrrg", ".rrrrrrrr.", "r.r....r.r"]
FOE_B = ["...rrrr...", ".rgrrrgrr.", "grrrrrrrrg", "gwwrrrrwwg", "grrkkkkrrg", ".rrrrrrrr.", "..r....r.."]

# An image and its sides in pixels.
struct Sprite
  image: Canvas.Image
  columns: Int
  rows: Int
end

struct World
  # Enemy center in world units, and where it was one fixed step ago.
  ex: Float
  px: Float
  hp: Int
  kills: Int
  cool: Float
  seed: Int
  cam: Camera2D.Camera2D
  player: Animation.Player
  zoom_tween: Animation.Tween
  pool: Particles.Pool
  chimney: Particles.Emitter
end

def color_of(letter: String) -> Int
  case letter
    "r" -> 0xFFFB4D5C
    "g" -> 0xFF4ADE80
    "w" -> 0xFFE8ECF8
    "k" -> 0xFF14141F
    _ -> 0
  end
end

def sprite(rows: List[String]) -> Sprite
  palette = (0...128).map { |_| 0 }
  for letter in "rgwk".chars
    palette = palette.set(letter.bytes[0], color_of(letter))
  end
  pixels = rows.join("").bytes
  Sprite(image: Canvas.image(rows[0].length, pixels, palette), columns: rows[0].length, rows: rows.size)
end

def new_world() -> World
  clip = Animation.Clip(frames: 2, fps: 6.0, play: Animation.Play.Loop)
  World(
    ex: -190.0,
    px: -190.0,
    hp: 3,
    kills: 0,
    cool: 0.0,
    seed: 7,
    cam: Camera2D.new_camera(Canvas.width(), Canvas.height()),
    player: Animation.new_player(clip),
    zoom_tween: Animation.new_tween(0.55, 1.0, 1.4, Animation.Ease.OutCubic),
    pool: Particles.new_pool(220),
    chimney: Particles.embers(TOWER_X, TOWER_Y - 16.0),
  )
end

# One fixed step: the enemy walks, the tower answers in range, sparks
# are born and age, the zoom settles in.
def fixed_step(world: World, dt: Float) -> World
  cam = world.cam
  if not Animation.done?(world.zoom_tween)
    tween = Animation.advance_tween(world.zoom_tween, dt)
    cam = Camera2D.zoomed(cam, Animation.value(tween))
    world = world.with(zoom_tween: tween)
  end

  player = Animation.advance(world.player, dt)
  ex = world.ex + ENEMY_SPEED * dt
  # A teleport this step leaves `prev_x` at the new place, so the
  # render interpolation never sweeps the enemy across the screen.
  prev_x = world.ex
  hp = world.hp
  kills = world.kills
  cool = world.cool - dt
  seed = world.seed + 101
  pool = world.pool

  view = Camera2D.visible(cam)
  if ex - ENEMY_W / 2.0 > view.x + view.w + 30.0
    ex = view.x - 30.0 - ENEMY_W / 2.0
    prev_x = ex
    hp = 3
  end

  enemy = Collision.box_at(ex, ENEMY_Y, ENEMY_W, ENEMY_H)
  range = Collision.circle_at(TOWER_X, TOWER_Y, TOWER_RANGE)
  if Collision.circle_box?(range, enemy) and cool <= 0.0
    cool = 0.7
    hp = hp - 1
    seed = seed + 17
    pool = Particles.burst(pool, ex, ENEMY_Y, 12, Particles.sparks(ex, ENEMY_Y), seed)
    if hp <= 0
      kills = kills + 1
      pool = Particles.burst(pool, ex, ENEMY_Y, 26, Particles.sparks(ex, ENEMY_Y, 0xFFFACC15), seed + 31)
      ex = view.x - 30.0 - ENEMY_W / 2.0
      prev_x = ex
      hp = 3
    end
  end

  made = Particles.emit(pool, world.chimney.with(x: TOWER_X, y: TOWER_Y - 16.0), dt, seed)
  pool = Particles.update(made.pool, dt, 24.0, 0.55)

  world.with(
    ex: ex,
    px: prev_x,
    hp: hp,
    kills: kills,
    cool: cool,
    seed: seed + 3,
    cam: cam,
    player: player,
    pool: pool,
    chimney: made.emitter,
  )
end

def back_arrow() -> Void
  Canvas.line(28.0, 22.0, 20.0, 30.0, 3.0, WHITE)
  Canvas.line(20.0, 30.0, 28.0, 38.0, 3.0, WHITE)
end

def spark(cam: Camera2D.Camera2D, part: Particles.Particle) -> Void
  at = Camera2D.to_screen(cam, part.x, part.y)
  if Camera2D.visible_circle?(cam, part.x, part.y, part.size)
    Canvas.circle(at.x, at.y, part.size * cam.zoom, part.color)
  end
end

def draw_floor(cam: Camera2D.Camera2D) -> Void
  view = Camera2D.visible(cam)
  top_left = Camera2D.to_screen(cam, view.x, view.y)
  bottom_right = Camera2D.to_screen(cam, view.x + view.w, view.y + view.h)
  Canvas.rect(top_left.x, top_left.y, bottom_right.x - top_left.x, bottom_right.y - top_left.y, 0.0, FLOOR)
  x = (view.x / 32.0).to_i!().to_f * 32.0
  while x < view.x + view.w
    top = Camera2D.to_screen(cam, x, view.y)
    bottom = Camera2D.to_screen(cam, x, view.y + view.h)
    Canvas.line(top.x, top.y, bottom.x, bottom.y, 1.0, GRID)
    x = x + 32.0
  end
  y = (view.y / 32.0).to_i!().to_f * 32.0
  while y < view.y + view.h
    left = Camera2D.to_screen(cam, view.x, y)
    right = Camera2D.to_screen(cam, view.x + view.w, y)
    Canvas.line(left.x, left.y, right.x, right.y, 1.0, GRID)
    y = y + 32.0
  end
end

def draw(world: World, loop: GameLoop.Loop, frames: List[Sprite]) -> Void
  cam = world.cam
  Canvas.clear(BLACK)
  draw_floor(cam)

  range_at = Camera2D.to_screen(cam, TOWER_X, TOWER_Y)
  Canvas.circle(range_at.x, range_at.y, TOWER_RANGE * cam.zoom, RANGE_COLOR)

  tower = Camera2D.to_screen(cam, TOWER_X - 13.0, TOWER_Y - 10.0)
  Canvas.rect(tower.x, tower.y, 26.0 * cam.zoom, 20.0 * cam.zoom, 3.0, 0xFF7A4526)
  Canvas.rect(tower.x + 7.0 * cam.zoom, tower.y - 7.0 * cam.zoom, 12.0 * cam.zoom, 8.0 * cam.zoom, 2.0, 0xFF4A2A18)

  # The enemy draws between its last two fixed states.
  at_x = world.ex
  if not loop.paused
    at_x = GameLoop.between(world.px, world.ex, loop.alpha)
  end
  enemy_box = Collision.box_at(at_x, ENEMY_Y, ENEMY_W, ENEMY_H)
  if Camera2D.visible_box?(cam, enemy_box.x, enemy_box.y, enemy_box.w, enemy_box.h)
    center = Camera2D.to_screen(cam, at_x, ENEMY_Y)
    foe = frames[world.player.frame]
    w = foe.columns.to_f * 2.2 * cam.zoom
    h = foe.rows.to_f * 2.2 * cam.zoom
    Canvas.sprite(foe.image, center.x - w / 2.0, center.y - h / 2.0, w, h)
    hp_at = Camera2D.to_screen(cam, at_x - 12.0, ENEMY_Y - ENEMY_H / 2.0 - 7.0)
    Canvas.rect(hp_at.x, hp_at.y, 24.0 * cam.zoom, 4.0, 1.0, 0xFF3A1218)
    Canvas.rect(hp_at.x, hp_at.y, 24.0 * cam.zoom * (world.hp.to_f / 3.0), 4.0, 1.0, 0xFFFB4D5C)
  end

  Particles.each(world.pool, ->(part) { spark(cam, part) })

  note = "#{loop.fps} fps   kills #{world.kills}   enemy hp #{world.hp}"
  if loop.paused
    note = note + "   PAUSED"
  end
  Canvas.text(Canvas.width() / 2.0, 38.0, 14.0, 0.5, GREY, note)
  back_arrow()
  if loop.paused
    Canvas.text(Canvas.width() - 24.0, 40.0, 18.0, 0.5, WHITE, ">")
  else
    Canvas.line(Canvas.width() - 34.0, 20.0, Canvas.width() - 34.0, 38.0, 4.0, WHITE)
    Canvas.line(Canvas.width() - 24.0, 20.0, Canvas.width() - 24.0, 38.0, 4.0, WHITE)
  end
end

def leaves?(event: Event) -> Bool
  case event
    Event.Back -> true
    Event.Down(_, x, y) -> y < BAR and x < 96.0
    _ -> false
  end
end

def pauses?(event: Event) -> Bool
  case event
    Event.Down(_, x, y) -> y < BAR and x > Canvas.width() - 70.0
    _ -> false
  end
end

def main() -> Void
  frames = [sprite(FOE_A), sprite(FOE_B)]
  world = new_world()
  loop = GameLoop.new_loop()
  anchor = Camera2D.Point(x: 0.0, y: 0.0)
  grab_cam = world.cam
  dragging = false

  while true
    event = Canvas.event()
    return if leaves?(event)

    if pauses?(event)
      if loop.paused
        loop = GameLoop.resume(loop)
      else
        loop = GameLoop.pause(loop)
      end
    end

    case event
      Event.Down(_, x, y) ->
        if not pauses?(event)
          dragging = true
          grab_cam = world.cam
          anchor = Camera2D.to_world(grab_cam, x, y)
        end
      Event.Move(_, x, y) ->
        if dragging
          here = Camera2D.to_world(grab_cam, x, y)
          world = world.with(
            cam: Camera2D.pan_to(grab_cam, grab_cam.x + anchor.x - here.x, grab_cam.y + anchor.y - here.y),
          )
        end
      Event.Up(_, _, _) -> dragging = false
      Event.Resize ->
        dragging = false
        world = world.with(cam: Camera2D.resized(world.cam, Canvas.width(), Canvas.height()))
      _ -> nil
    end

    loop = GameLoop.advance_now(loop)
    while GameLoop.steps_ready(loop) > 0
      world = fixed_step(world, loop.fixed)
      loop = GameLoop.stepped(loop)
    end

    draw(world, loop, frames)
    Canvas.present()
  end
end
