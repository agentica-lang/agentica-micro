import {Serial} from "../../boards/qemu/serial"

def main() -> Void
  port = Serial.open(0, 115200).unwrap!
  Task.sleep(9223372036854775807)
  Serial.close(port)
end
