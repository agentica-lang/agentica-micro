import {Serial} from "../../boards/qemu/serial"

def main() -> Void
  port = Serial.open(0, 115200).unwrap!
  greeting = "hi #{1 + 1}\n".bytes
  puts(Serial.write(port, greeting + "ok\n".bytes).unwrap!)
  Serial.close(port)
end
