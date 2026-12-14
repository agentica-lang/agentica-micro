import {Serial} from "../../boards/qemu/serial"

def one(port: Serial.Port) -> Bool
  return Serial.read(port, 1, 10000).ok?
end

def kept(port: Serial.Port) -> Bool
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
  a = Task.spawn(&one, port)
  b = Task.spawn(&kept, port)
  c = Task.spawn(&one, port)
  Task.sleep(1)
  _ = busy(500)
  Task.cancel(a)
  Task.cancel(c)
  puts(Task.await(b))
  first = Serial.read(port, 4, 100).unwrap!
  second = Serial.read(port, 4, 100).unwrap!
  puts(Serial.write(port, first).unwrap!)
  puts(Serial.write(port, second).unwrap!)
end
