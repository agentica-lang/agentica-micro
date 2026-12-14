import {Serial} from "../../boards/qemu/serial"

def short(port: Serial.Port) -> Bool
  return Serial.read(port, 1, 5).ok?
end

def long(port: Serial.Port) -> Bool
  return Serial.read(port, 1, 1000).ok?
end

def main() -> Void
  port = Serial.open(0, 115200).unwrap!
  a = Task.spawn(&short, port)
  b = Task.spawn(&long, port)
  puts(Task.await(a))
  puts(Task.await(b))
end
