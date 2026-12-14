import {Serial} from "../../boards/qemu/serial"

def reader(port: Serial.Port) -> Bool
  return Serial.read(port, 4, 10000).ok?
end

def probe() -> Bool
  return Serial.open(1, 9600).ok?
end

def main() -> Void
  port = Serial.open(0, 115200).unwrap!
  t = Task.spawn(&reader, port)
  Task.sleep(10)
  Serial.close(port)
  puts(Task.await(t))
  puts(Serial.read(port, 1, 0).ok?)
  puts(Serial.open(0, 115200).ok?)
  puts(probe())
  puts(probe())
  Task.sleep(1)
  puts(probe())
end
