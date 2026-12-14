import {Serial} from "../../boards/qemu/serial"

def main() -> Void
  puts(Serial.read(Serial.open(0, 115200).unwrap!, 4, 50).ok?)
  puts(Serial.open(0, 115200).ok?)
end
