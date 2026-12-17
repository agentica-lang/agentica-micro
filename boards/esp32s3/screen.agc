# The badge screen (ST7789) of the ESP32-S3 board (micro's ESP32-S3
# adapter). The firmware embeds the GIFs of fixtures/esp32s3/gifs/,
# each named by its file stem; the program loads one by name, steps
# the frames and closes it.

host module Screen
  resource Clip

  # Opens the embedded GIF of that name ("demo" for demo.gif) and
  # shows its first frame. Fails for an unknown name, while another
  # clip is open, and where the board has no screen player.
  def load_gif(name: String) -> Result[Clip]

  # Shows the next frame and returns its delay in milliseconds,
  # or -1 when any key is down or the GIF ended. A key stops the
  # playback and closes the clip, so a later `next` fails.
  def next(clip: Clip) -> Result[Int]

  # Stops the playback and clears the screen.
  def close(clip: Clip) -> Void

  # Switches to the cleared panel canvas ("draw") or back to
  # ordinary text on the panel ("text"). While in draw mode
  # stdout is dropped; drawing goes through this module. Any
  # other name fails, as does "draw" with no panel to draw on.
  def mode(name: String) -> Result[Void]

  # Draws a line of the given width (clamped to 1..16) in a
  # packed RGB565 color (clamped to 0..65535). Coordinates are
  # clamped to -512..1024; off-panel drawing is clipped.
  def line(x1: Int, y1: Int, x2: Int, y2: Int, color: Int, width: Int) -> Result[Void]

  # Draws a filled rectangle in a packed RGB565 color, with the
  # same clamping as `line` (sizes to 0..1024).
  def rect(x: Int, y: Int, w: Int, h: Int, color: Int) -> Result[Void]

  # Draws text at a panel position in a packed RGB565 color,
  # with the same clamping as `line`.
  def text(x: Int, y: Int, color: Int, text: String) -> Result[Void]

  # Shows what was drawn since the last present.
  def present() -> Result[Void]

  # Polls the badge keyboard once: the byte of a key going down,
  # or -1 when no key is down. Never waits, and polling spends
  # the key: a GIF playing does not stop, and the next `next`
  # will not see it. The arrow keys report 28 (left), 29 (right),
  # 30 (up) and 31 (down).
  def key() -> Int
end
