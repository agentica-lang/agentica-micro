import {Gpio} from "../../boards/qemu/gpio"

def main() -> Void
  pin = Gpio.open(0).unwrap!
  puts(Gpio.write(pin, true).ok?)
  puts(Gpio.set_output(pin, true).ok?)
  Gpio.write(pin, true).unwrap!
  puts(Gpio.read(pin).unwrap!)
  Gpio.write(pin, false).unwrap!
  puts(Gpio.read(pin).unwrap!)
  Gpio.write(pin, true).unwrap!
  puts(Gpio.read(pin).unwrap!)
  puts(Gpio.set_output(pin, false).ok?)
  puts(Gpio.open(0).ok?)
  puts(Gpio.open(2).ok?)
end
