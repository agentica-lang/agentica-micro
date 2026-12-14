import {Serial} from "../../boards/qemu/serial"

def reader(port: Serial.Port) -> Bool
  return Serial.read(port, 4, 10000).ok?
end

def main() -> Void
  old = Serial.open(0, 115200).unwrap!
  t = Task.spawn(&reader, old)
  Task.sleep(1)
  Serial.close(old)
  fresh = Serial.open(0, 115200).unwrap!
  puts(Task.await(t))
  data = Serial.read(fresh, 4, 100).unwrap!
  puts(Serial.write(fresh, data).unwrap!)
end
