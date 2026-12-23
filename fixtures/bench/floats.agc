# Arithmetic on Float locals: a position that moves, bounces and is measured.
def main() -> Void
  steps = 5000 * (System.args.size + 1)
  x = 10.0
  y = 20.0
  dx = 3.5
  dy = 2.25
  near = 0
  way = 0.0
  for _ in 0...steps
    x = x + dx * 0.5
    y = y + dy * 0.5
    if x < 0.0 || x > 720.0
      dx = -dx
    end
    if y < 0.0 || y > 1280.0
      dy = -dy
    end
    ax = x - 360.0
    ay = y - 640.0
    if ax * ax + ay * ay < 40000.0
      near += 1
    end
    way += Math.sqrt(dx * dx + dy * dy) * 0.5
  end
  puts("floats #{steps}: #{near} #{way.round}")
end
