import {Gpio} from "../../boards/qemu/gpio"

def light(number: Int) -> Bool
  pin = Gpio.open(number).unwrap!
  Gpio.set_output(pin, true).unwrap!
  Gpio.write(pin, true).unwrap!
  return true
end

def free(number: Int) -> Bool
  return Gpio.open(number).ok?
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

def touch(pin: Gpio.Pin) -> Bool
  return Gpio.set_output(pin, true).ok?
end

def grab(number: Int) -> Void
  pin = Gpio.open(number).unwrap!
  _ = [pin, pin].size
end

# A board frees a dropped pin at the end of the turn: each sleep ends one.
def main() -> Void
  _ = light(0)
  Task.sleep(1)
  puts(free(0))
  Task.sleep(1)
  grab(0)
  Task.sleep(1)
  puts(free(0))
  Task.sleep(1)
  puts(free(0))
  Task.sleep(1)
  puts(handed(0))
  Task.sleep(1)
  puts(free(0))
  Task.sleep(1)
  puts([0].map(&light))
  Task.sleep(1)
  puts(free(0))
  Task.sleep(1)
  puts([Gpio.open(0).unwrap!].map(&touch))
  Task.sleep(1)
  puts(free(0))
  # Widens main to 13 registers, so that each callee has only registers that
  # it shares with its caller; without it the tail_call clear goes untested.
  puts([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12].size)
end
