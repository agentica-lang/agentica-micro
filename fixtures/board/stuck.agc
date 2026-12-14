import {Gpio} from "../../boards/qemu/gpio"
import {Serial} from "../../boards/qemu/serial"

def main() -> Void
  port = Serial.open(0, 115200).unwrap!
  pin = Gpio.open(0).unwrap!
  Gpio.set_output(pin, true).unwrap!
  Gpio.write(pin, true).unwrap!
  Task.sleep(9223372036854775807)
  Serial.close(port)
end
