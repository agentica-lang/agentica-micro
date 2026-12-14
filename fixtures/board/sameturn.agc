import {Serial} from "../../boards/qemu/serial"

def reader(port: Serial.Port) -> Bool
  return Serial.read(port, 1, 10000).ok?
end

def busy(n: Int) -> Int
  total = 0
  for i in 0...n
    total = total + i
  end
  return total
end

def main() -> Void
  port = Serial.open(0, 115200).unwrap!
  t = Task.spawn(&reader, port)
  _ = busy(500)
  Task.cancel(t)
  first = Serial.read(port, 4, 100).unwrap!
  second = Serial.read(port, 4, 100).unwrap!
  puts(Serial.write(port, first).unwrap!)
  puts(Serial.write(port, second).unwrap!)
end
