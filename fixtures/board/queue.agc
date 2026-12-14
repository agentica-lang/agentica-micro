import {Serial} from "../../boards/qemu/serial"

def echo(port: Serial.Port) -> Void
  data = Serial.read(port, 1, 1000).unwrap!
  _ = Serial.write(port, data).unwrap!
end

def first(port: Serial.Port) -> Int
  echo(port)
  return 1
end

def second(port: Serial.Port) -> Int
  echo(port)
  return 2
end

def main() -> Void
  port = Serial.open(0, 115200).unwrap!
  a = Task.spawn(&first, port)
  b = Task.spawn(&second, port)
  puts(Task.await(b))
  puts(Task.await(a))
  puts(Serial.read(port, 1, 0).ok?)
end
