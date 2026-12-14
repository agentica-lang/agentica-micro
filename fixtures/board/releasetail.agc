import {Gpio} from "../../boards/qemu/gpio"

def check(n: Int) -> Bool
  return Gpio.open(n).ok?
end

def hold(n: Int) -> Bool
  _pin = Gpio.open(n).unwrap!
  return check(n)
end

def burn(n: Int) -> Void
  i = 0
  while i < n
    i = i + 1
  end
end

def pad(n: Int) -> Void
  i = 0
  while i < n
    i = i + 1
    j = i
    if j < 0
      puts(j)
    end
  end
end

# Turns end at many points between the tail call to check and its first
# write to R1, where hold's pin was; the pin must be free there too. The
# list widens main so that hold's registers lie under the floor.
def main() -> Void
  count = 0
  j = 0
  while j < 8
    k = 250
    while k < 300
      Task.sleep(1)
      pad(j)
      burn(k)
      if hold(0)
        count = count + 1
      end
      k = k + 1
    end
    j = j + 1
  end
  puts(count)
  puts([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12].size)
end
