# The block of a T.build that calls a template and names another with &: the constants that only they read are built.
SIZES = [1, 2, 3]
WEIGHTS = [10, 20]

struct Point
  x: Int
end

struct Stats
  count: Int
end

def width[T](value: T) -> Int
  total = SIZES.size
  comptime for field in T.members
    total += field.name.length
  end

  total
end

def weight[T](value: T) -> Int
  total = WEIGHTS.sum
  comptime for field in T.members
    total += field.name.length
  end

  total
end

def apply(f: Fn[Point, Int], point: Point) -> Int = f.call(point)

def main() -> Void
  made = Stats.build do |field| width(Point(x: field.name.length)) end

  puts(made.unwrap!.count)

  named = Stats.build do |field| apply(&weight, Point(x: field.name.length)) end

  puts(named.unwrap!.count)
end
