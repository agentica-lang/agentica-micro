## Sprite animation over plain frame data, and small tweens between two
## values. A clip is a count of frames at a rate; the glue owns the
## images and picks frame `frame(player)` each draw. Atlas slicing is
## arithmetic here (`source`), pixels live in the glue.

enum Play
  # Wrap to the first frame.
  Loop
  # Stay on the last frame.
  Once
  # Go up to the last frame and back down to the first.
  PingPong
end

enum Ease
  Linear
  Smooth
  OutCubic
  InOut
end

struct Clip
  frames: Int = 1
  # Frames per second.
  fps: Float = 8.0
  play: Play = Play.Loop
end

## The state of one clip playing: where in time it is, which frame that
## is, and whether the last advance stepped into that frame (`entered`),
## which is the frame event a game hooks sounds or shrinks to.
struct Player
  clip: Clip
  time: Float = 0.0
  frame: Int = 0
  entered: Bool = false
  done: Bool = false
end

## One rectangle of an atlas cut in a row of `columns` cells of the given
## size: frame `index` reads across, then down. The glue draws the image
## whole or its cuts, as its screen does.
struct Source
  x: Float
  y: Float
  w: Float
  h: Float
end

## A value travelling from `from` to `to` over `duration` seconds.
struct Tween
  from: Float = 0.0
  to: Float = 0.0
  duration: Float = 1.0
  kind: Ease = Ease.Linear
  elapsed: Float = 0.0
end

def new_player(clip: Clip) -> Player = Player(clip: clip, frame: 0)

## Advance by `dt` seconds. `entered` says the raw frame index moved
## on this step, compared old against new: crossing a whole cycle and
## landing back on the same frame still counts as entered. `done`
## belongs to `Once` alone, and holds once it rests on its last frame.
## Degenerate clips never advance: at most one frame, or no frames per
## second, stays at frame 0 — and only a one-frame `Once` counts as
## done there, resting on its only frame, which is its last.
def advance(player: Player, dt: Float) -> Player
  if dt < 0.0
    dt = 0.0
  end
  clip = player.clip
  if clip.frames <= 1 or clip.fps <= 0.0
    return player.with(entered: false, frame: 0, done: player.done or (clip.play == Play.Once and clip.frames <= 1))
  end
  time = player.time + dt
  if time < 0.0
    time = 0.0
  end
  frame = (time * clip.fps).to_i!()
  before = (player.time * clip.fps).to_i!()
  entered = frame != before
  done = player.done
  count = clip.frames
  case clip.play
    Play.Loop -> frame = frame % count
    Play.Once ->
      if frame >= count
        frame = count - 1
        done = true
      end
      if before >= count
        entered = false
      end
    Play.PingPong ->
      span = (count - 1) * 2
      if span <= 0
        frame = 0
      else
        at = frame % span
        frame = at
        if at >= count
          frame = span - at
        end
      end
  end
  player.with(time: time, frame: frame, entered: entered, done: done)
end

## Back to the first frame, and playing again.
def restart(player: Player) -> Player = player.with(time: 0.0, frame: 0, entered: false, done: false)

def source(index: Int, columns: Int, cell_w: Float, cell_h: Float) -> Source
  cols = columns
  if cols < 1
    cols = 1
  end
  at = index
  if at < 0
    at = 0
  end
  Source(x: (at % cols).to_f * cell_w, y: (at / cols).to_f * cell_h, w: cell_w, h: cell_h)
end

# ---- easing and tweens

## Easing of a part 0.0 to 1.0': out of range clamps to the ends.
def ease(kind: Ease, part: Float) -> Float
  t = part.clamp(0.0, 1.0)
  case kind
    Ease.Linear -> t
    Ease.Smooth -> t * t * (3.0 - 2.0 * t)
    Ease.OutCubic ->
      rest = 1.0 - t
      1.0 - rest * rest * rest
    Ease.InOut ->
      if t < 0.5
        4.0 * t * t * t
      else
        rest = 1.0 - t
        1.0 - 4.0 * rest * rest * rest
      end
  end
end

def new_tween(from: Float, to: Float, duration: Float, kind: Ease = Ease.Linear) -> Tween
  Tween(from: from, to: to, duration: duration, kind: kind)
end

## Advance and keep the new tween; read it with `value` and `done?`.
## A negative step stands still: a finished tween never unfinishes.
def advance_tween(tween: Tween, dt: Float) -> Tween
  if dt < 0.0
    dt = 0.0
  end
  tween.with(elapsed: tween.elapsed + dt)
end

def done?(tween: Tween) -> Bool = tween.duration <= 0.0 or tween.elapsed >= tween.duration

def value(tween: Tween) -> Float
  return tween.to if tween.duration <= 0.0
  part = (tween.elapsed / tween.duration).clamp(0.0, 1.0)
  tween.from + (tween.to - tween.from) * ease(tween.kind, part)
end
