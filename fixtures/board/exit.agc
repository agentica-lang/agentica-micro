import {Serial} from "../../boards/qemu/serial"

def reader(port: Serial.Port) -> Bool
  return Serial.read(port, 4, 10000).ok?
end

def main() -> Void
  port = Serial.open(0, 115200).unwrap!
  _ = Task.spawn(&reader, port)
  Task.sleep(10)
  System.exit(3)
end
