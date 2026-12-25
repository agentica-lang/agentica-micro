import {Gpio} from "../../boards/qemu/gpio"

def free(number: Int) -> Bool
  return Gpio.open(number).ok?
end

def same(x: Bool) -> Bool
  return x
end

def top(number: Int) -> Bool
  pin = Gpio.open(number).unwrap!
  size = [pin, pin].size
  _ = size
  return same(true)
end

# top keeps a pin copy in its last register, R4, then makes a tail call;
# the list widens main so that the caller and the callee share R4.
def main() -> Void
  puts(top(0))
  Task.sleep(1)
  puts(free(0))
  puts([1, 2, 3, 4, 5, 6, 7, 8].size)
end
