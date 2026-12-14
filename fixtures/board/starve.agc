import {Serial} from "../../boards/qemu/serial"

def reader(port: Serial.Port) -> Bool
  return Serial.read(port, 4, 1000).ok?
end

def main() -> Void
  quiet = Serial.open(1, 115200).unwrap!
  port = Serial.open(0, 115200).unwrap!
  t = Task.spawn(&reader, port)
  Task.sleep(1)
  puts(Serial.read(quiet, 4, 1000).ok?)
  Task.cancel(t)
end
