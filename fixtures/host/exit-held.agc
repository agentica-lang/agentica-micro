host module Board
  resource Counter

  def create() -> Counter
  def read(n: Int) -> Bytes
end

def keeper() -> Board.Counter
  return Board.create()
end

def sender(box: Channel[Board.Counter]) -> Int
  box.send(Board.create(), 5000).unwrap!
  box.send(Board.create(), 5000).unwrap!
  return Board.read(4).size
end

def main() -> Void
  _ = Task.spawn(&keeper)
  box: Channel[Board.Counter] = Channel.new(2)
  _ = Task.spawn(&sender, box)
  _ = box.recv(5000).unwrap!
  puts("done")
end
