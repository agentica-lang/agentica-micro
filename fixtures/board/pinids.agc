import {Gpio} from "../../boards/qemu/gpio"

def hold(number: Int) -> Bool
  _pin = Gpio.open(number).unwrap!
  Task.sleep(5)
  return true
end

def main() -> Void
  t = Task.spawn(&hold, 0)
  Task.sleep(1)
  kept = Gpio.open(1).unwrap!
  Gpio.set_output(kept, true).unwrap!
  _ = Task.await(t)
  Task.sleep(1)
  again = Gpio.open(0).unwrap!
  Gpio.set_output(again, true).unwrap!
  Gpio.write(again, true).unwrap!
  puts(Gpio.read(kept).unwrap!)
  puts(Gpio.read(again).unwrap!)
end
