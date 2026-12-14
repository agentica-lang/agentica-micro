import {Serial} from "../../boards/qemu/serial"

def main() -> Void
  port = Serial.open(0, 115200).unwrap!
  echoing = true
  while echoing
    case Serial.read(port, 64, 200)
      ok(data) -> _ = Serial.write(port, data).unwrap!
      error(_) -> echoing = false
    end
  end
end
