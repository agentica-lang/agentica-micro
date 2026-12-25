import {Gpio} from "../../boards/qemu/gpio"

def free(number: Int) -> Bool
  return Gpio.open(number).ok?
end

def grab(number: Int) -> Bool
  other = number + 1
  pin = Gpio.open(number + other - 1).unwrap!
  return Gpio.set_output(pin, true).ok?
end

def same(x: Bool) -> Bool
  return x
end

def handed(number: Int) -> Bool
  other = number + 1
  pin = Gpio.open(number).unwrap!
  Gpio.set_output(pin, true).unwrap!
  return same(other > 0)
end

# main has 3 registers: the pin in R2 of grab, and of handed when it makes
# its tail call, is the last that the caller and the callee share.
def main() -> Void
  puts(1 + 2)
  puts(grab(0))
  Task.sleep(1)
  puts(free(0))
  Task.sleep(1)
  puts(handed(0))
  Task.sleep(1)
  puts(free(0))
end
