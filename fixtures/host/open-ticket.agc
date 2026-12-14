host module Board
  def read(n: Int) -> Bytes
  def wait() -> Void
end

def reader(n: Int) -> Bool
  Board.read(n)
  return true
end

def main() -> Void
  a = Task.spawn(&reader, 1)
  b = Task.spawn(&reader, 2)
  _c = Task.spawn(&reader, 3)
  Board.wait()
  puts(Task.await(a))
  Board.wait()
  Task.cancel(b)
  Board.wait()
  puts("end")
end
