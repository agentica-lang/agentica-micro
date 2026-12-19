## A fixed-timestep game loop, extracted from the hand-rolled `Pace` of the
## arcade fixture. The simulation advances in steps of `fixed` seconds no
## matter how irregular the frames are; rendering interpolates between the
## last two simulation states with `alpha` (see `between`).
##
##     loop = GameLoop.new_loop()
##     while true
##       loop = GameLoop.advance_now(loop)   # dt from Time.monotonic_ns()
##       while GameLoop.steps_ready(loop) > 0 and not loop.paused
##         world = update(world, loop.fixed)
##         loop = GameLoop.stepped(loop)
##       end
##       draw(world, GameLoop.alpha(loop))
##       Canvas.present()
##     end
##
## The loop never waits and never presents: the host glue owns both, so the
## same module runs over any screen. `advance(loop, now_ns)` is the pure
## core with the clock injected; `advance_now(loop)` reads the clock.

## The pace of a program: the fixed step, what is owed of it, and the frame
## rate measured over half-second windows, as the arcade `Pace` counted it.
struct Loop
  # Seconds per simulation step. A frame grants at most `max_steps` of
  # them; time past that is dropped, so a stall never spirals.
  fixed: Float = 0.016
  max_steps: Int = 5
  # A frame longer than this counts as this much, for the same reason.
  max_frame: Float = 0.25
  last_ns: Int = 0
  acc: Float = 0.0
  # How far into the next step the leftover accumulator sits, 0.0 to 1.0
  # (whole steps still owed sit in `acc`). Valid between the last two
  # simulation states once the owed steps are drained (`steps_ready`
  # is 0); render then draws at `between(prev, now, alpha)`.
  alpha: Float = 0.0
  paused: Bool = false
  # Frames shown since `since_ns`, and the rate of the last closed window.
  frames: Int = 0
  since_ns: Int = 0
  fps: Int = 0
end

## A loop at 60 steps a second, started now. Out-of-range settings are
## clamped here instead of failing later: a non-positive `fixed` takes
## the default step, `max_steps` under 1 takes 1, and a negative
## `max_frame` takes 0.
def new_loop(fixed: Float = 0.016, max_steps: Int = 5, max_frame: Float = 0.25) -> Loop
  step = fixed
  if step <= 0.0
    step = 0.016
  end
  steps = max_steps
  if steps < 1
    steps = 1
  end
  frame = max_frame
  if frame < 0.0
    frame = 0.0
  end
  now = Time.monotonic_ns()
  Loop(fixed: step, max_steps: steps, max_frame: frame, last_ns: now, since_ns: now)
end

## The loop for a clock that reads `now_ns`. While paused the clock still
## moves, so resuming grants no catch-up burst.
def advance(loop: Loop, now_ns: Int) -> Loop
  frames = loop.frames + 1
  span = now_ns - loop.since_ns
  base = loop
  if span >= 500000000 and span > 0
    base = loop.with(since_ns: now_ns, frames: 0, fps: (frames * 1000000000 + span / 2) / span)
    frames = 0
  end

  return base.with(last_ns: now_ns, acc: 0.0, alpha: 0.0, frames: frames) if loop.paused

  dt = (now_ns - loop.last_ns).to_f / 1000000000.0
  if dt < 0.0
    dt = 0.0
  end
  if dt > loop.max_frame
    dt = loop.max_frame
  end

  acc = loop.acc + dt
  cap = loop.fixed * loop.max_steps.to_f
  if acc > cap
    acc = cap
  end
  base.with(last_ns: now_ns, acc: acc, alpha: fraction(acc, loop.fixed), frames: frames)
end

## `advance` with the monotonic clock read here.
def advance_now(loop: Loop) -> Loop = advance(loop, Time.monotonic_ns())

## Fixed steps the accumulator holds now. Take them with `stepped`.
def steps_ready(loop: Loop) -> Int
  return 0 if loop.paused or loop.fixed <= 0.0
  (loop.acc / loop.fixed).to_i!()
end

## One fixed step spent: the accumulator drops by `fixed` and `alpha`
## follows what is left. Spending with none owed changes nothing.
def stepped(loop: Loop) -> Loop
  return loop if steps_ready(loop) == 0
  acc = loop.acc - loop.fixed
  if acc < 0.0
    acc = 0.0
  end
  loop.with(acc: acc, alpha: fraction(acc, loop.fixed))
end

def pause(loop: Loop) -> Loop = loop.with(paused: true, acc: 0.0, alpha: 0.0)

## Resuming at `now_ns`: the paused time stands still for the loop, so
## the next `advance` grants no catch-up burst. The pure mirror of
## `resume`, with the clock injected.
def resume_at(loop: Loop, now_ns: Int) -> Loop = loop.with(paused: false, last_ns: now_ns)

## Resuming re-reads the clock on the next `advance`, so the paused time
## is never simulated.
def resume(loop: Loop) -> Loop = resume_at(loop, Time.monotonic_ns())

## Between two states of a value: `alpha` 0.0 is `prev`, 1.0 is `now`.
## Read `alpha` after draining the owed steps (`steps_ready` is 0), as
## the fixture does: then it sits between the last two states.
def between(prev: Float, now: Float, alpha: Float) -> Float
  part = alpha.clamp(0.0, 1.0)
  prev + (now - prev) * part
end

private

# The part of a whole step in `acc`, 0.0 to 1.0.
def fraction(acc: Float, fixed: Float) -> Float
  return 0.0 if fixed <= 0.0
  steps = acc / fixed
  steps - steps.to_i!().to_f
end
