host module Board
  def echo(x: Int) -> Int
end

def read(n: Int) -> Int
  return Board.echo(n)
end

def main() -> Void
  IO.inspect(Task.await(Task.spawn(&read, 1)))
end
