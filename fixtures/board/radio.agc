host module Radio
  def send(data: Int) -> Bool
end

def main() -> Void
  puts(Radio.send(1))
end
