import {Gpio} from "../../boards/qemu/gpio"

def light(number: Int) -> Bool
  pin = Gpio.open(number).unwrap!
  Gpio.set_output(pin, true).unwrap!
  Gpio.write(pin, true).unwrap!
  return Gpio.read(pin).unwrap!
end

def main() -> Void
  puts(Task.await(Task.spawn(&light, 1)))
  Task.sleep(1)
  pin = Gpio.open(1).unwrap!
  puts(Gpio.read(pin).unwrap!)
end
