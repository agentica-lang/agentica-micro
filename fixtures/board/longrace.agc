import {Serial} from "../../boards/qemu/serial"

def reader(port: Serial.Port) -> Bool
  return Serial.read(port, 4, 10000).ok?
end

def busy(n: Int) -> Int
  total = 0
  for i in 0...n
    total = total + i
  end
  return total
end

def hog(n: Int) -> Int
  return busy(n)
end

def main() -> Void
  port = Serial.open(0, 115200).unwrap!
  t = Task.spawn(&reader, port)
  _h = Task.spawn(&hog, 5000)
  _ = busy(500)
  Task.cancel(t)
  case Serial.read(port, 4, 100)
    ok(data) -> puts(Serial.write(port, data).unwrap!)
    error(_) -> puts("lost")
  end
end
