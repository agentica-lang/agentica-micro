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
  a = Task.spawn(&reader, port)
  b = Task.spawn(&reader, port)
  Task.sleep(1)
  _ = busy(500)
  Task.cancel(b)
  Task.cancel(a)
  data = Serial.read(port, 4, 100).unwrap!
  puts(Serial.write(port, data).unwrap!)
end
