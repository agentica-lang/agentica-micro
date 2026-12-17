host module Board
  def echo(message: List[Int]) -> List[Int]
end

def main() -> Void
  values = (0...8192).to_a
  Task.sleep(1)
  _ = Board.echo(values)
end
