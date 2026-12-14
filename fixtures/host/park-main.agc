host module Board
  def read(n: Int) -> Bytes
end

def main() -> Void
  puts(Board.read(1).size)
end
