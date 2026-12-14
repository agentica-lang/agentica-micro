# The UARTs of the QEMU MPS2-AN385 board (micro's QEMU adapter). Port 0 is
# QEMU's first serial line.
host module Serial
  resource Port

  # Opens UART `number` (0 to 4) at `baud` bits per second.
  def open(number: Int, baud: Int) -> Result[Port]

  # Sends what the transmitter takes now; returns how many bytes.
  def write(port: Port, data: Bytes) -> Result[Int]

  # Waits up to `timeout_ms` for 1 to `max` bytes; an error when none came.
  # Reads waiting on one port get the bytes in the order they were made.
  def read(port: Port, max: Int, timeout_ms: Int) -> Result[Bytes]

  # Closes the port; it also closes when its last copy drops.
  def close(port: Port) -> Void
end
