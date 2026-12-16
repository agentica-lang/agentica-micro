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
end
