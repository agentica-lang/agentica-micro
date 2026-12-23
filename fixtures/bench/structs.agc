# The frame of a game: small structs in lists, each moved and tested.
struct Vec2
  x: Float
  y: Float
end

enum State
  Moving(Int)
  Resting
end

struct Body
  id: Int
  at: Vec2
  speed: Vec2
  health: Int
  state: State
end

struct Shot
  at: Vec2
  power: Int
end

def bounced(at: Float, most: Float, speed: Float) -> Float
  if at < 0.0 || at > most
    return -speed
  end
  speed
end

def moved(body: Body) -> Body
  x = body.at.x + body.speed.x
  y = body.at.y + body.speed.y
  state = case body.state
    State.Moving(1) -> State.Resting
    State.Moving(n) -> State.Moving(n - 1)
    State.Resting -> State.Moving(body.id % 7 + 1)
  end
  speed = Vec2(x: bounced(x, 720.0, body.speed.x), y: bounced(y, 1280.0, body.speed.y))
  body.with(at: Vec2(x: x, y: y), speed: speed, state: state)
end

def near(body: Body, shot: Shot) -> Bool
  dx = body.at.x - shot.at.x
  dy = body.at.y - shot.at.y
  dx * dx + dy * dy < 900.0
end

def damage(body: Body, shot: Shot) -> Int
  if near(body, shot)
    return shot.power
  end
  0
end

def hit(body: Body, shots: List[Shot]) -> Body
  health = shots.reduce(body.health) do |left, shot|
    left - damage(body, shot)
  end
  if health == body.health
    return body
  end
  body.with(health: health)
end

def main() -> Void
  bodies = (0...100).map do |i|
    at = Vec2(x: (i * 37 % 720).to_f, y: (i * 91 % 1280).to_f)
    speed = Vec2(x: (i % 5 - 2).to_f, y: (i % 3 + 1).to_f)
    Body(id: i, at: at, speed: speed, health: 1000000, state: State.Resting)
  end
  frames = 10 * (System.args.size + 1)
  for _ in 0...frames
    shots = bodies.take(12).map do |b| Shot(at: b.at, power: 1) end
    bodies = bodies.map do |b| hit(moved(b), shots) end
  end
  total = bodies.reduce(0) do |acc, b| acc + b.health end
  puts("structs #{frames}: #{total}")
end
