host module Board
  def read(n: Int) -> Bytes
end

def reader(n: Int) -> Int
  return Board.read(n).size
end

def main() -> Void
  _ = Task.spawn(&reader, 1)
  second = Task.spawn(&reader, 2)
  puts(Task.await(second))
end
