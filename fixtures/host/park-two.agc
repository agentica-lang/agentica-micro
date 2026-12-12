host module Board
  def read(n: Int) -> Bytes
  def total(b: Bytes) -> Int
end

def reader(n: Int) -> Int
  return Board.total(Board.read(n))
end

def quick() -> Int
  return 7
end

def main() -> Void
  r = Task.spawn(&reader, 2)
  q = Task.spawn(&quick)
  puts(Task.await(q))
  puts(Task.await(r))
end
