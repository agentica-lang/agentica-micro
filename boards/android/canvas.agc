# The screen and the touch input of the Android app (micro's android
# adapter). Positions and sizes are in dp from the top left corner, so a
# finger covers about 48 on any phone. Colors are 0xAARRGGBB.
#
# A frame holds about 37,000 lines, or 52,000 circles. A shape past that is
# refused with RUNTIME-HOST, and the frame keeps what it had.
#
# One task draws: they all share the frame, and `present` is refused with
# RUNTIME-HOST while another task waits in it.

# A finger on the screen, the back button, or nothing new. A touch that the
# system takes away, such as by a gesture, ends with Up(-1.0, -1.0).
#
# Text is what was typed, pasted or picked on the phone's keyboard, or
# typed on a hardware one: 1 character or more, with no line breaks or
# other control characters (they come as spaces). Put it at the cursor.
# Backspace removes the one character (as `String.length` counts them)
# before the cursor, if there is one. A keyboard that corrects a word
# sends the Backspaces and the new Text, so apply them in order.
enum Event
  Down(Float, Float)
  Move(Float, Float)
  Up(Float, Float)
  Back
  Text(String)
  Backspace
  Enter
  Idle
end

host module Canvas
  def width() -> Float

  # The height above the phone's keyboard while it is open.
  def height() -> Float

  # Fills the screen and drops what this frame drew before. A frame
  # starts empty and black: draw all of it each time.
  def clear(color: Int) -> Void

  # A filled rectangle with corners of the given radius.
  def rect(x: Float, y: Float, w: Float, h: Float, radius: Float, color: Int) -> Void

  def circle(x: Float, y: Float, radius: Float, color: Int) -> Void

  # A line with round ends.
  def line(x1: Float, y1: Float, x2: Float, y2: Float, width: Float, color: Int) -> Void

  # A filled polygon through the points, given as x1, y1, x2, y2... Fewer
  # than 3 points, or an x without its y, is RUNTIME-HOST.
  def polygon(points: List[Float], color: Int) -> Void

  # One line of text on the baseline `y`. `anchor` is where `x` falls in
  # it: 0.0 its start, 0.5 its middle, 1.0 its end.
  def text(x: Float, y: Float, size: Float, anchor: Float, color: Int, text: String) -> Void

  # Shows the frame and waits until the screen has taken it, so a loop
  # that presents runs at the screen's rate.
  def present() -> Void

  # The oldest input not read yet. Never waits. Past 256 unread events the
  # oldest Move is dropped, then the oldest touch or Back, and typed input
  # only when nothing else is left. A long text comes as several Text
  # events of at most 4 KiB; past 64 KiB its end is dropped.
  def event() -> Event

  # Shows or hides the phone's keyboard. Call it with `true` each time the
  # cursor is put somewhere, also when the keyboard is open: the next word
  # starts there. The user may close it with the back button, which is then
  # not a Back.
  def keyboard(open: Bool) -> Void
end
