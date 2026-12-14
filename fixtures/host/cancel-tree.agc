host module Board
  def read(n: Int) -> Bytes
  def wait() -> Void
end

def reader(n: Int) -> Bool
  Board.read(n)
  return true
end

def parent(ready: Channel[Bool]) -> Bool
  _a = Task.spawn(&reader, 1)
  _b = Task.spawn(&reader, 2)
  ready.send(true, 5000).unwrap!
  Task.sleep(60000)
  return true
end

def main() -> Void
  ready: Channel[Bool] = Channel.new(1)
  t = Task.spawn(&parent, ready)
  puts(ready.recv(5000).unwrap!)
  Board.wait()
  Task.cancel(t)
  puts("cancelled")
end
