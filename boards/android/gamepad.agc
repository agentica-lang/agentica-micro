# The game controllers of an Android phone, by USB or Bluetooth: only how they
# are now, so a program compares two reads to know what was just pressed. First
# VM only, like Canvas.
#
# `pad` is a place, 0 to 3. A controller takes the first free one when it comes
# and keeps it while it is connected; a fifth one waits for a place. One with no
# axes, not even for its arrows, is not heard. In a place with no controller
# nothing is down and every axis is 0.0. Another `pad`, or an axis that is not
# below, is RUNTIME-HOST.
#
# The buttons, by their place on the controller and not by their letter, each
# with its value in the mask:
#
#        1  south, the A of an Xbox       256  select, also called back or view
#        2  east                          512  start, also called menu
#        4  west                        1,024  the left stick, pressed
#        8  north                       2,048  the right stick, pressed
#       16  left shoulder               4,096  up
#       32  right shoulder              8,192  down
#       64  left trigger               16,384  left
#      128  right trigger              32,768  right
#
# The axes:
#
#   0  left stick, x     2  right stick, x     4  left trigger
#   1  left stick, y     3  right stick, y     5  right trigger
#
# A stick goes from -1.0 to 1.0, with x to the right and y down, and a trigger
# from 0.0 to 1.0. They are as the controller gives them: one at rest is seldom
# at 0.0, so leave out the small values. A trigger that is only a button stays
# at 0.0 as an axis.
#
# When the app is hidden or loses the focus, all is let go. A controller gives
# no `Event`, so it does not end a `Canvas.wait`: read it at each frame. Its
# buttons do not come as `Event.Back`, `Event.Enter` or `Event.Text` while the
# program draws. On a screen of the UI kit they are also for its widgets: they
# move over them, press them and go back, as with no `Gamepad`.

host module Gamepad
  # Whether there is a controller in this place.
  def connected(pad: Int) -> Bool

  # The sum of the values of the buttons that are down, and of those pressed
  # since the last call, so a press shorter than a frame is seen once:
  # `Gamepad.buttons(0).bit_and(1) != 0` is south. Call it once a frame.
  def buttons(pad: Int) -> Int

  # Where a stick or a trigger is now.
  def axis(pad: Int, axis: Int) -> Float
end
