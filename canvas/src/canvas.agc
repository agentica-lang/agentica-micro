## The screen and the input of an app: a program draws frames of shapes, texts
## and images, and reads what the user did. The platform gives the functions; a
## note that starts with "On Android" is of micro's android adapter only.
##
## Positions and sizes are in units of the platform from the top left corner.
## On Android the unit is the dp, so a finger covers about 48 on any phone.
## Colors are 0xAARRGGBB.
##
## A shape past what a frame can hold is refused with RUNTIME-HOST, and the
## frame keeps what it had. On Android a frame holds about 37,000 lines, or
## 52,000 circles.
##
## One task draws: they all share the frame, and `present` is refused with
## RUNTIME-HOST while another task waits in it.

## A finger on the screen, the back button, what was typed, or nothing new.
## The inputs of every kind come in one queue, in order, so they are all here.
## A finger may be the pointer of a mouse while its button is down, and a
## platform with no back button never sends Back.
##
## Down, Move and Up carry the id of the finger, as the platform gives it: none
## is promised to stay the same between touches, and one id is for one touch at
## a time. Every finger down is followed: after its Down come its Moves, until
## its Up where it lifted. A touch that the system takes away, such as by a
## gesture, ends every finger still down with Up(id, -1.0, -1.0).
##
## Text is what was typed, pasted or picked on a keyboard, one on the screen or
## a hardware one: 1 character or more, with no line breaks or other control
## characters (they come as spaces). Put it at the cursor. Backspace removes
## the one character (as `String.length` counts them) before the cursor, if
## there is one. A keyboard that corrects a word sends the Backspaces and the
## new Text, so apply them in order.
##
## Resize says that `width()` or `height()` changed since the last one, such
## as when the keyboard opens: read them again and draw. It is never dropped,
## and comes before the input that waits.
##
## Widget is the use of a widget, on a platform that shows a tree of its own
## widgets (on Android, `AndroidCanvas.tree`): the version of the tree that was
## on the screen, the number of the widget in it, the number of the value it
## sends (0 for a press), the value, and the text of a field. Of the values of
## one widget in a row, only the last unread one comes.
##
## Sensor is a reading of a sensor the program asked for (on Android, with
## `Phone.sensors`): the kind is 0 for the accelerometer and 1 for the
## gyroscope, then the three axes as the device gives them (for the
## accelerometer, m/s² including gravity; for the gyroscope, rad/s). Of the
## readings of one kind, only the last unread one comes. While the app is
## paused none is queued, and the ones queued at the pause are dropped.
enum Event
  Down(Int, Float, Float)
  Move(Int, Float, Float)
  Up(Int, Float, Float)
  Back
  Text(String)
  Backspace
  Enter
  Resize
  Widget(Int, Int, Int, Int, String)
  Sensor(Int, Float, Float, Float)
  Idle
end

## The screen: a frame is drawn, then shown by `present`.
host module Canvas
  resource Image

  def width() -> Float

  ## The height above the keyboard of the screen, while one is open.
  def height() -> Float

  ## Fills the screen and drops what this frame drew before. A frame
  ## starts empty and black: draw all of it each time.
  def clear(color: Int) -> Void

  ## A filled rectangle with corners of the given radius.
  def rect(x: Float, y: Float, w: Float, h: Float, radius: Float, color: Int) -> Void

  def circle(x: Float, y: Float, radius: Float, color: Int) -> Void

  ## A line with round ends.
  def line(x1: Float, y1: Float, x2: Float, y2: Float, width: Float, color: Int) -> Void

  ## A filled polygon through the points, given as x1, y1, x2, y2... Fewer
  ## than 3 points, or an x without its y, is RUNTIME-HOST.
  def polygon(points: List[Float], color: Int) -> Void

  ## One line of text on the baseline `y`. `anchor` is where `x` falls in
  ## it: 0.0 its start, 0.5 its middle, 1.0 its end.
  def text(x: Float, y: Float, size: Float, anchor: Float, color: Int, text: String) -> Void

  ## An image for `sprite`, in rows of `columns` pixels from the top left
  ## one. A pixel is the place of its color in the palette, from 0;
  ## 0x00000000 is a clear one.
  ##
  ## Make a sprite once and keep it. Make the image of a fire or of a small
  ## screen again for each frame: an image goes away when the program drops it
  ## and no frame shows it, so the new one needs room next to the one on the
  ## screen and the one that waits for it (see `present`).
  ##
  ## RUNTIME-HOST for rows that are not whole, a pixel that is not in the
  ## palette, or an image past the limits of the platform. On Android a side is
  ## 1 to 2,048 pixels, with 17 MiB of images at a time: 4 bytes for a pixel
  ## and 256 for an image.
  def image(columns: Int, pixels: Bytes, palette: List[Int]) -> Image

  ## A PNG bundled with the app, loaded as an image like `image` makes one:
  ## `name` is a path in the files of the app (on Android, its assets), such as
  ## "tiles.png" or "fx/tiles.png". The picture keeps its alpha (0x00000000 is
  ## clear; the colours of pixels with a low alpha may round a little), is not
  ## scaled, and counts toward the same limit of images. Make it once and keep
  ## it, as `image`.
  ##
  ## RUNTIME-HOST when there is no file under `name`, when it is not a PNG or
  ## does not decode, or past the limits of `image`. The sides come from the
  ## header and are refused before the picture is decoded.
  def load(name: String) -> Image

  ## Draws the image over the rectangle, as one shape with sharp pixels. With
  ## a negative `w` it is mirrored, over the one from `x` to `x - w`. With a
  ## negative `h` nothing is drawn. The whole image, not turned and not
  ## tinted: that is `sprite_atlas` with its own rect, 0.0 and 0xFFFFFFFF.
  def sprite(image: Image, x: Float, y: Float, w: Float, h: Float) -> Void

  ## Draws the part of the image at `src_x, src_y`, `src_w` by `src_h`
  ## pixels (from the top left one), over the rectangle, as one shape
  ## with sharp pixels and with a negative `w` mirrored, as in `sprite`.
  ## `rotation` is in degrees clockwise around the centre of the
  ## rectangle (of the mirrored one, with a negative `w`). `tint` is
  ## 0xAARRGGBB multiplied into the pixels: its RGB multiplies the image
  ## and its A is the alpha it is drawn with, so 0xFFFFFFFF draws the
  ## image as it is. A source rect that is not inside the image (a
  ## negative origin, or past an edge) draws nothing.
  def sprite_atlas(image: Image, x: Float, y: Float, w: Float, h: Float, src_x: Int, src_y: Int, src_w: Int, src_h: Int, rotation: Float, tint: Int) -> Void

  ## Hands the frame to the screen, which takes one each time it refreshes.
  ## Does not wait for it when the screen has taken the one before: the other
  ## tasks have their turn and the program goes on. While that one still
  ## waits, `present` waits too, so a loop never runs faster than the screen
  ## for long, and a slow one does not lose a whole refresh.
  ##
  ## - The screen takes every frame, in order. `present` returns before the
  ##   frame is seen, so a touch may show one refresh later than with
  ##   `present_waits(true)`.
  ## - Two frames may come close together: advance time by the clock, not by
  ##   counting frames.
  ## - On Android, while the app is hidden the program stands still, and the
  ##   waiting frame shows when it is back.
  ## - The last frame of a program that ends is shown. These are not: one whose
  ##   `present` is cancelled, or cut by the end of the program, while the one
  ##   before still waits; and one that waits when the program fails, as the
  ##   failure takes its place. On Android `AndroidCanvas.vulkan` has a few more.
  ## - The frame that waits holds its images, beside the one on the screen.
  def present() -> Void

  ## `true` makes each `present` from now on wait until the screen has taken
  ## its own frame: the shortest delay from a touch to the screen, for a
  ## program that draws well within a refresh. One that needs a little longer
  ## than a refresh then shows every second one. A run starts with `false`.
  def present_waits(on: Bool) -> Void

  ## The oldest input not read yet. Never waits. A long text may come as several
  ## Text events, and a platform may drop the oldest input of a program that does
  ## not read. On Android, past 256 unread events the oldest Move is dropped,
  ## then the oldest touch, Back or Widget, and typed input only when nothing
  ## else is left; a Text has at most 4 KiB, and past 64 KiB the end of what was
  ## typed at once is dropped.
  def event() -> Event

  ## Waits until there is an event to read, so many milliseconds at most; not
  ## at all when there is one. The other tasks run meanwhile. A program that
  ## draws only when something changes waits here. One task waits at a time: in
  ## another one, and with a negative time, it is RUNTIME-HOST.
  def wait(timeout_ms: Int) -> Void
end
