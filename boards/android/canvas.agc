# The screen and the touch input of the Android app (micro's android
# adapter). Positions and sizes are in dp from the top left corner, so a
# finger covers about 48 on any phone. Colors are 0xAARRGGBB.
#
# A frame holds about 37,000 lines, or 52,000 circles. A shape past that is
# refused with RUNTIME-HOST, and the frame keeps what it had.
#
# One task draws: they all share the frame, and `present` is refused with
# RUNTIME-HOST while another task waits in it.

# A finger on the screen, the back button, or nothing new. Down, Move and
# Up carry the id of the finger, as Android gives it: none is promised to
# stay the same between touches, and one id is for one touch at a time.
# Every finger down is followed: after its Down come its Moves, until
# its Up where it lifted. A touch that the system takes away, such as
# by a gesture, ends every finger still down with Up(id, -1.0, -1.0).
#
# Text is what was typed, pasted or picked on the phone's keyboard, or
# typed on a hardware one: 1 character or more, with no line breaks or
# other control characters (they come as spaces). Put it at the cursor.
# Backspace removes the one character (as `String.length` counts them)
# before the cursor, if there is one. A keyboard that corrects a word
# sends the Backspaces and the new Text, so apply them in order.
#
# Resize says that `width()` or `height()` changed since the last one, such
# as when the keyboard opens: read them again and draw. It is never dropped,
# and comes before the input that waits.
#
# Widget is the use of a widget of a tree (`Canvas.tree`): the version of the
# tree that was on the screen, the number of the widget in it, the number of
# the value it sends (0 for a press), the value, and the text of a field. Of
# the values of one widget in a row, only the last unread one comes.
#
# Sensor is a reading of a sensor the program asked for (`Phone.sensors`):
# the kind is 0 for the accelerometer and 1 for the gyroscope, then the
# three axes as the phone gives them (for the accelerometer, m/s² including
# gravity; for the gyroscope, rad/s). Of the readings of one kind, only the
# last unread one comes. While the app is paused none is queued, and the
# ones queued at the pause are dropped.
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

host module Canvas
  resource Image
  resource Sheet
  resource Layer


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

  # An image for `sprite`, in rows of `columns` pixels from the top left
  # one. A pixel is the place of its color in the palette, from 0;
  # 0x00000000 is a clear one.
  #
  # Make a sprite once and keep it. Make the image of a fire or of a small
  # screen again for each frame: an image goes away when the program drops it
  # and no frame shows it, so the new one needs room next to the one on the
  # screen and the one that waits for it (see `present`).
  #
  # RUNTIME-HOST for rows that are not whole, a side that is not 1 to 2,048
  # pixels, a pixel that is not in the palette, or past 17 MiB of images at a
  # time, with 4 bytes for a pixel and 256 for an image.
  def image(columns: Int, pixels: Bytes, palette: List[Int]) -> Image

  # A PNG bundled with the app, loaded as an image like `image` makes
  # one: `name` is a path in the app's assets, such as "tiles.png" or
  # "fx/tiles.png". The picture keeps its alpha (0x00000000 is clear;
  # the colours of pixels with a low alpha may round a little), is
  # not scaled, and counts toward the same 17 MiB of images. Make
  # it once and keep it, as `image`.
  #
  # RUNTIME-HOST when there is no asset under `name`, when it is not a
  # PNG or does not decode, when a side is not 1 to 2,048 pixels, or
  # past the 17 MiB. The sides come from the header and are refused
  # before the picture is decoded.
  def load(name: String) -> Image

  # Draws the image over the rectangle, as one shape with sharp pixels. With
  # a negative `w` it is mirrored, over the one from `x` to `x - w`. With a
  # negative `h` nothing is drawn. The whole image, not turned and not
  # tinted: that is `sprite_atlas` with its own rect, 0.0 and 0xFFFFFFFF.
  def sprite(image: Image, x: Float, y: Float, w: Float, h: Float) -> Void

  # Draws the part of the image at `src_x, src_y`, `src_w` by `src_h`
  # pixels (from the top left one), over the rectangle, as one shape
  # with sharp pixels and with a negative `w` mirrored, as in `sprite`.
  # `rotation` is in degrees clockwise around the centre of the
  # rectangle (of the mirrored one, with a negative `w`). `tint` is
  # 0xAARRGGBB multiplied into the pixels: its RGB multiplies the image
  # and its A is the alpha it is drawn with, so 0xFFFFFFFF draws the
  # image as it is. A source rect that is not inside the image (a
  # negative origin, or past an edge) draws nothing.
  def sprite_atlas(image: Image, x: Float, y: Float, w: Float, h: Float, src_x: Int, src_y: Int, src_w: Int, src_h: Int, rotation: Float, tint: Int) -> Void

  # The cells of an image, to draw each one by its number: in rows of `columns`
  # from the top left one, each of `cell` by `cell` pixels. A cell is `size` dp
  # a side at scale 1.0, and `foot` is the part of it above the point it is
  # drawn at: 0.5 for its middle, 1.0 for its lower edge. `inset` leaves out so
  # many pixels at each edge, where the next cell could show; the rest keeps its
  # size.
  #
  # Make it once and keep it, as an image. It holds the image, so the program
  # may drop that one.
  #
  # RUNTIME-HOST for a row of cells that is not in the image, a side, `columns`
  # or `size` that is not above zero, a negative `inset` or one that leaves
  # nothing, a number that is not finite, or past 1,024 sheets at a time.
  def sheet(image: Image, columns: Int, cell: Int, inset: Int, size: Float, foot: Float) -> Sheet

  # Draws the cell `index`, from 0, at the point, as `sprite_atlas` does but
  # with less work for the program. A negative `scale` mirrors it. `turn` is in
  # degrees clockwise around its middle, and `tint` as in `sprite_atlas`. It
  # draws nothing for an index that is not in the sheet, such as -1 for an empty
  # place, a scale of zero, a number that is not finite, or a place that is off
  # the screen, so there is no need to look before.
  def cell(sheet: Sheet, index: Int, x: Float, y: Float, scale: Float, turn: Float, tint: Int) -> Void

  # From `record` to `keep`, what the program draws goes to a layer and not to
  # the frame: to record a map or a still picture once, and draw it in each
  # frame with one call. A layer takes all the 2D drawings, also those off the
  # screen and other layers, which are copied into it. It holds its images.
  #
  # RUNTIME-HOST for a `keep` with no `record`, or when all the layers take more
  # than 1 MiB: 256 bytes for each, 56 for a sprite or a cell, and 20 to 28 for
  # a circle, a line or a rectangle. Also for a `clear`, a `tree`, a `present`,
  # a `Scene.draw` or another `record` before the `keep`: the layer is then
  # lost, and the frame goes on as it was before `record`.
  def record() -> Void
  def keep() -> Layer

  # Draws the layer: a point `px, py` of it goes to `x + px * scale,
  # y + py * scale`, and its sizes are times `scale` too. What is off the screen
  # is left out, each drawing by itself. Nothing is drawn with a scale that is
  # not above zero or a number that is not finite.
  def layer(layer: Layer, x: Float, y: Float, scale: Float) -> Void

  # Starts a frame that is a tree of Android's own widgets in place of
  # shapes, and gives its version. `heard` is the number of the last value
  # that the program has answered. `ui.agc` is the module for it.
  def tree(heard: Int) -> Int

  # A frame with the last tree again, under a new version that it gives.
  def same_tree(heard: Int) -> Int

  # The next widget of the tree, each one before its children; `ui/wire.agc`
  # has the numbers. RUNTIME-HOST for one that does not fit where it is, or
  # past 2,000 widgets, 256 KiB of text or 14 levels.
  def widget(kind: Int, flags: Int, value: Int, children: Int, texts: List[String]) -> Void

  # Hands the frame to the screen, which takes one each time it refreshes.
  # Does not wait for it when the screen has taken the one before: the other
  # tasks have their turn and the program goes on. While that one still
  # waits, `present` waits too, so a loop never runs faster than the screen
  # for long, and a slow one does not lose a whole refresh.
  #
  # - The screen takes every frame, in order. `present` returns before the
  #   frame is seen, so a touch may show one refresh later than with
  #   `present_waits(true)`.
  # - Two frames may come close together: advance time by the clock, not by
  #   counting frames.
  # - While the app is hidden the program stands still, and the waiting frame
  #   shows when it is back. The last frame of a program that ends is shown.
  # - These frames are not shown: one whose `present` is cancelled, or cut by
  #   the end of the program, while the one before still waits; one that
  #   waits when the program fails, as the failure takes its place; and with
  #   `vulkan`, one taken while the size changes, the app is being hidden,
  #   the GPU gives no image in time, or Vulkan fails while it draws it,
  #   one presented just before `vulkan(false)` (turn it off, then draw), and
  #   seldom one that is next to a frame which Vulkan leaves to Java.
  # - The frame that waits holds its images, beside the one on the screen.
  def present() -> Void

  # `true` makes each `present` from now on wait until the screen has taken
  # its own frame: the shortest delay from a touch to the screen, for a
  # program that draws well within a refresh. One that needs a little longer
  # than a refresh then shows every second one. A run starts with `false`.
  def present_waits(on: Bool) -> Void

  # The oldest input not read yet. Never waits. Past 256 unread events the
  # oldest Move is dropped, then the oldest touch, Back or Widget, and typed
  # input only when nothing else is left. A long text comes as several Text
  # events of at most 4 KiB; past 64 KiB its end is dropped.
  def event() -> Event

  # Waits until there is an event to read, so many milliseconds at most; not
  # at all when there is one. The other tasks run meanwhile. A program that
  # draws only when something changes waits here. One task waits at a time: in
  # another one, and with a negative time, it is RUNTIME-HOST.
  def wait(timeout_ms: Int) -> Void

  # Shows or hides the phone's keyboard. Call it with `true` each time the
  # cursor is put somewhere, also when the keyboard is open: the next word
  # starts there. The user may close it with the back button, which is then
  # not a Back.
  def keyboard(open: Bool) -> Void

  # The Vulkan backend, opt-in per case: `vulkan(true)` asks whether this
  # device may draw the frame's shapes and sprites on Vulkan instead of
  # the Java painter, and answers `false` (nothing changes) when it may
  # not. `vulkan(false)` hands the screen back. Clears, rects, circles,
  # lines, polygons, sprites and texts draw there, in the order of the calls.
  # A text is written once for each size and then costs as a sprite. The
  # texts of one frame share an image of 2,048 by 1,024 pixels.
  #
  # Some frames are left to the Java painter, whole, and Vulkan draws the next
  # one again: a tree, one whose texts do not fit there, with more than 1,024
  # images, with a polygon that crosses itself or has more than 2,048 points,
  # or with a clear that is not opaque. `adb logcat -s agentica` says why, once
  # for each reason. Going to Java and back takes about two refreshes
  # more: a program with many such frames is better with `vulkan(false)`.
  # Vulkan goes off for good only when the device fails.
  #
  # `vulkan(true)` waits until the screen has taken the frames from before it:
  # ask once, as a call for each frame waits for the screen each time. A `vulkan(false)` from another task meanwhile makes
  # it answer `false`.
  def vulkan(on: Bool) -> Bool
end
