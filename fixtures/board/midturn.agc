import {Serial} from "../../boards/qemu/serial"

def reader(port: Serial.Port) -> Int
  data = Serial.read(port, 4, 1000).unwrap!
  return Serial.write(port, data).unwrap!
end

def main() -> Void
  port = Serial.open(0, 115200).unwrap!
  t = Task.spawn(&reader, port)
  Task.sleep(5)
  puts(Serial.read(port, 4, 50).ok?)
  puts(Task.await(t))
end
