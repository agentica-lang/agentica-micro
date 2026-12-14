import {Gpio} from "../../boards/qemu/gpio"

def main() -> Void
  puts(Gpio.open(0).ok?)
  puts(Gpio.open(0).ok?)
end
