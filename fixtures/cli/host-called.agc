host module Serial
  def open(port: Int, baud: Int) -> Int
end

def main() -> Void
  IO.inspect(Serial.open(1, 9600))
end
