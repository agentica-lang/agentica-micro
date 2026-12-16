# The badge screen (ST7789) of the ESP32-S3 board (micro's ESP32-S3
# adapter). The firmware decodes its embedded GIF; the program
# opens it, steps the frames and closes it.

host module Screen
  resource Clip

  # Opens the embedded GIF and shows its first frame. Fails where
  # the board has no screen player.
  def open() -> Result[Clip]

  # Shows the next frame and returns its delay in milliseconds,
  # or -1 when any key is down (the key stops the playback).
  def next(clip: Clip) -> Result[Int]

  # Stops the playback and clears the screen.
  def close(clip: Clip) -> Void

  # Switches how stdout is read: "draw" takes panel commands
  # (`L`, `R`, `F`, ...) on a cleared canvas, "text" clears the
  # panel and takes ordinary text again. Any other name fails.
  def mode(name: String) -> Result[Void]

  # Draws a line of the given width in a packed RGB565 color.
  def line(x1: Int, y1: Int, x2: Int, y2: Int, color: Int, width: Int) -> Result[Void]

  # Draws a filled rectangle in a packed RGB565 color.
  def rect(x: Int, y: Int, w: Int, h: Int, color: Int) -> Result[Void]

  # Draws text at a panel position in a packed RGB565 color.
  def text(x: Int, y: Int, color: Int, text: String) -> Result[Void]

  # Shows what was drawn since the last present.
  def present() -> Result[Void]

  # Polls the badge keyboard once: the byte of a key going down,
  # or -1 when no key is down. Never waits. The arrow keys
  # report 28 (left), 29 (right), 30 (up) and 31 (down).
  def key() -> Int
end
