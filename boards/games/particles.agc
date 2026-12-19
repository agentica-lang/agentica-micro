## A particle pool and emitters over plain data: position, velocity,
## age, size, color, and a `kind` the glue reads as it likes (a shape, a
## sprite, a frame). This generalizes the embers of the arcade fixture:
## sparks that are born, rise or burst, fade, and are reused, never
## allocated again. Drawing stays in the glue, through `each` below.
##
## Randomness is a caller-given `seed` advanced per spawn (the same
## `noise` the arcade fixture uses), so a run is reproducible and the
## module needs no clock or entropy of its own.

## One spark in the pool. `life` is its whole span in seconds, `age` how
## much of it has passed; a particle with `age >= life` is free to reuse.
struct Particle
  x: Float = 0.0
  y: Float = 0.0
  vx: Float = 0.0
  vy: Float = 0.0
  age: Float = 0.0
  life: Float = 1.0
  size: Float = 1.0
  color: Int = 0
  kind: Int = 0
end

## A fixed-size pool: `parts` never grows past the capacity it was made
## with. Spawning takes the first free slot; into a full pool it
## replaces slots in rotation from `cursor`, so a burst spreads over
## the pool instead of re-picking one slot.
struct Pool
  parts: List[Particle] = []
  cursor: Int = 0
end

## Where sparks come from: a point, an aim direction, a rate, and the
## spreads of angle, speed and life around them. `angle` is radians, 0
## along +x; -1.5708 aims up.
struct Emitter
  x: Float = 0.0
  y: Float = 0.0
  angle: Float = 0.0
  spread: Float = 0.5
  speed: Float = 60.0
  speed_spread: Float = 30.0
  life: Float = 1.0
  life_spread: Float = 0.5
  size: Float = 3.0
  size_spread: Float = 1.5
  rate: Float = 20.0
  color: Int = 0xFFFFFFFF
  kind: Int = 0
  # Sparks waiting between frames, so a rate reads the same at any fps.
  owed: Float = 0.0
end

## What `emit` gives back: the pool with the new sparks and the emitter
## with its leftover sparks still owed.
struct Emitted
  pool: Pool
  emitter: Emitter
end

def new_pool(capacity: Int) -> Pool
  parts: List[Particle] = []
  for _ in 0...capacity
    parts = parts.push(Particle(life: 0.0))
  end
  Pool(parts: parts)
end

## The sparks up now, in pool order: what the glue draws.
def alive(pool: Pool) -> List[Particle] = pool.parts.select { |part| part.age < part.life }

def alive_count(pool: Pool) -> Int = alive(pool).size

## Call `draw` on every live spark. The glue maps `kind`, `size` and
## `color` to its shapes or sprites; this module paints nothing.
def each(pool: Pool, draw: Fn[Particle, Void]) -> Void
  for part in alive(pool)
    draw.call(part)
  end
end

## Advance every spark: age, move, and slow or pull it by `gravity`.
## `drag` is the share of speed kept per second (1.0 keeps all of it).
def update(pool: Pool, dt: Float, gravity_y: Float = 0.0, drag: Float = 1.0) -> Pool
  if dt < 0.0
    dt = 0.0
  end
  keep = drag.clamp(0.0, 1.0)
  decay = 1.0
  if keep <= 0.0 and dt > 0.0
    decay = 0.0
  elsif keep < 1.0
    decay = Math.exp(dt * Math.log(keep))
  end
  pool.with(
    parts: pool.parts.map do |part|
      next_part = part
      if part.age < part.life
        next_part = part.with(
          x: part.x + part.vx * dt,
          y: part.y + part.vy * dt,
          vx: part.vx * decay,
          vy: part.vy * decay + gravity_y * dt,
          age: part.age + dt,
        )
      end
      next_part
    end,
  )
end

## Spawn from an emitter for `dt` seconds, at `rate` a second, and give
## the emitter back with its leftover sparks owed. The count is capped
## at the pool's free slots, and the leftover owed is capped at the
## pool's capacity: past that the excess is discarded, so a stall
## cannot turn the emitter into a permanent filler that ignores the
## rate. A negative `dt` or `rate` counts as 0. Deterministic in
## `seed`; the caller advances it however it likes between calls.
def emit(pool: Pool, emitter: Emitter, dt: Float, seed: Int) -> Emitted
  if dt < 0.0
    dt = 0.0
  end
  rate = emitter.rate
  if rate < 0.0
    rate = 0.0
  end
  owed = emitter.owed + rate * dt
  count = owed.to_i!()
  if count < 0
    count = 0
  end
  free = pool.parts.size - alive_count(pool)
  if count > free
    count = free
  end
  after = burst(pool, emitter.x, emitter.y, count, emitter, seed)
  leftover = owed - count.to_f
  if leftover > pool.parts.size.to_f
    leftover = pool.parts.size.to_f
  end
  if leftover < 0.0
    leftover = 0.0
  end
  Emitted(pool: after, emitter: emitter.with(owed: leftover))
end

## Born at once: `count` sparks from `x`, `y` at `emitter`'s spreads,
## aimed from `emitter`'s direction. A hit burst is this with count > 0
## and a wide spread; ambient embers are a rate through `emit`. The
## caller sizes `count` (0 or more, around the pool's capacity): past
## a full pool the later sparks replace earlier ones in rotation.
def burst(pool: Pool, x: Float, y: Float, count: Int, emitter: Emitter, seed: Int) -> Pool
  out = pool
  for index in 0...count
    at = seed + index * 101
    angle = emitter.angle + (chance(at) * 2.0 - 1.0) * emitter.spread
    speed = emitter.speed + (chance(at + 1) * 2.0 - 1.0) * emitter.speed_spread
    if speed < 0.0
      speed = 0.0 - speed
    end
    life = emitter.life + (chance(at + 2) * 2.0 - 1.0) * emitter.life_spread
    if life <= 0.05
      life = 0.05
    end
    size = emitter.size + (chance(at + 3) * 2.0 - 1.0) * emitter.size_spread
    if size < 0.5
      size = 0.5
    end
    out = spawn(
      out,
      Particle(
        x: x,
        y: y,
        vx: Math.cos(angle) * speed,
        vy: Math.sin(angle) * speed,
        life: life,
        size: size,
        color: emitter.color,
        kind: emitter.kind,
      ),
    )
  end
  out
end

## An emitter of embers rising from `x`, `y`: the arcade flame's sparks,
## upward and widening only by drag in the glue that draws them.
def embers(x: Float, y: Float, color: Int = 0xFFFDD34D) -> Emitter
  Emitter(
    x: x,
    y: y,
    angle: 0.0 - 1.5708,
    spread: 0.6,
    speed: 36.0,
    speed_spread: 22.0,
    life: 1.4,
    life_spread: 0.8,
    size: 3.0,
    size_spread: 1.6,
    rate: 26.0,
    color: color,
  )
end

## An emitter of hit sparks thrown every way (a full turn of spread).
def sparks(x: Float, y: Float, color: Int = 0xFFFFFFFF) -> Emitter
  Emitter(
    x: x,
    y: y,
    angle: 0.0,
    spread: 3.1416,
    speed: 110.0,
    speed_spread: 70.0,
    life: 0.55,
    life_spread: 0.35,
    size: 3.5,
    size_spread: 2.0,
    color: color,
  )
end

private

# Put `spark` in the first free slot. When the pool is full, replace
# the slot at the cursor and advance it, so consecutive spawns walk
# the pool instead of re-picking one slot (a fresh cohort all has age
# 0.0, which an oldest-first pick would keep returning).
def spawn(pool: Pool, spark: Particle) -> Pool
  return pool if pool.parts.size == 0
  for index in 0...pool.parts.size
    return pool.with(parts: pool.parts.set(index, spark)) if pool.parts[index].age >= pool.parts[index].life
  end
  at = pool.cursor % pool.parts.size
  if at < 0
    at = at + pool.parts.size
  end
  pool.with(parts: pool.parts.set(at, spark), cursor: (at + 1) % pool.parts.size)
end

def noise(seed: Int) -> Int
  mixed = seed % 2147483647
  if mixed < 0
    mixed = mixed + 2147483647
  end
  mixed = (mixed * 48271 + 11) % 2147483647
  (mixed * (mixed % 65521 + 3)) % 2147483647
end

def chance(seed: Int) -> Float = (noise(seed) % 100000).to_f / 100000.0
