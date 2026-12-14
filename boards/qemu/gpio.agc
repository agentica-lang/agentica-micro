# The pins of the QEMU MPS2-AN385 board (micro's QEMU adapter): pins 0 and 1
# are the two user LEDs of the FPGA, outputs only.
host module Gpio
  resource Pin

  # Opens pin `number`; it starts as an input.
  def open(number: Int) -> Result[Pin]

  # Makes the pin an output (true) or an input (false).
  def set_output(pin: Pin, output: Bool) -> Result[Void]

  # Drives an output pin high (true) or low (false).
  def write(pin: Pin, high: Bool) -> Result[Void]

  # The level of the pin.
  def read(pin: Pin) -> Result[Bool]
end
