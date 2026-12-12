host module Board
  def read(n: Int) -> Result[Int]
end

def show(n: Int) -> Void
  case Board.read(n)
    ok(x) -> puts(x)
    error(e) -> puts("#{e.kind}: #{e.message}")
  end
end

def main() -> Void
  show(1)
  show(2)
end
