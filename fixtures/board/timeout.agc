import {Serial} from "../../boards/qemu/serial"

def main() -> Void
  port = Serial.open(0, 115200).unwrap!
  puts(Serial.read(port, 4, 0).ok?)
  puts(Serial.read(port, 4, 50).ok?)
  puts(Serial.read(port, 0, 50).ok?)
  puts(Serial.read(port, 4, -1).ok?)
  puts(Serial.open(0, 9600).ok?)
  puts(Serial.open(1, 0).ok?)
  puts(Serial.open(-1, 9600).ok?)
end
