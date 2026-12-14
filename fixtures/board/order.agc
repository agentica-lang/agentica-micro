import {Serial} from "../../boards/qemu/serial"

def other() -> Void
  puts("other")
end

def main() -> Void
  port = Serial.open(0, 115200).unwrap!
  t = Task.spawn(&other)
  puts(Serial.read(port, 1, 0).ok?)
  puts("main")
  Task.await(t)
end
