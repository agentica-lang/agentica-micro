host module Board
  def read(n: Int) -> Bytes
end

def worker(ready: Channel[Bool]) -> Bool
  ready.send(true, 5000).unwrap!
  Board.read(4)
  return true
end

def main() -> Void
  ready: Channel[Bool] = Channel.new(1)
  t = Task.spawn(&worker, ready)
  puts(ready.recv(5000).unwrap!)
  Task.cancel(t)
  puts("cancelled")
end
