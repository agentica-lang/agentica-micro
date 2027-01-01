## What the screen of the Android app (micro's android adapter) has beside the
## `Canvas` of the package `canvas`: Vulkan, the phone's keyboard, and a tree of
## Android's own widgets in place of shapes. It is the same screen: a frame is
## shown by `Canvas.present`, and the input comes from `Canvas.event`.
##
## In a web page `vulkan` only turns the meshes of `Scene` on and off,
## `keyboard` does nothing and the calls of a tree fail with RUNTIME-HOST. On iOS
## the last two are the same, but there only Vulkan draws, so `vulkan` answers
## what it is asked and changes nothing.

## The calls that only Android has.
host module AndroidCanvas
  ## The Vulkan backend, opt-in per case: `vulkan(true)` asks whether this
  ## device may draw the frame's shapes and sprites on Vulkan instead of
  ## the Java painter, and answers `false` (nothing changes) when it may
  ## not. `vulkan(false)` hands the screen back. Clears, rects, circles,
  ## lines, polygons, sprites and texts draw there, in the order of the calls.
  ## A text is written once for each size and then costs as a sprite. The
  ## texts of one frame share an image of 2,048 by 1,024 pixels.
  ##
  ## Some frames are left to the Java painter, whole, and Vulkan draws the next
  ## one again: a tree, one whose texts do not fit there, with more than 1,024
  ## images, with a polygon that crosses itself or has more than 2,048 points,
  ## or with a clear that is not opaque. `adb logcat -s agentica` says why, once
  ## for each reason. Going to Java and back takes about two refreshes
  ## more: a program with many such frames is better with `vulkan(false)`.
  ## When the device or the surface is lost, a frame does not end in time or
  ## there is no memory, Vulkan starts again by itself, and the last frame shows
  ## once more. If that fails too it goes off. It may then come back by itself
  ## when the app has a new window, as after it was hidden, or when the program
  ## asks again. After any other failure, or an answer `false`, it is off until
  ## the program asks.
  ##
  ## With Vulkan these frames may not show either: one from when the size
  ## changes, the app is being hidden, the GPU gives no image in time or Vulkan
  ## fails, if a newer one is there; one presented just before `vulkan(false)`:
  ## turn it off, then draw; and seldom one that is next to a frame which Vulkan
  ## leaves to Java.
  ##
  ## `vulkan(true)` waits until the screen has taken the frames from before it:
  ## ask once, as a call for each frame waits for the screen each time. A
  ## `vulkan(false)` from another task meanwhile makes it answer `false`.
  ##
  ## A web page has no Vulkan and no Java painter: its GPU draws each frame,
  ## with no call of this. There `vulkan(true)` answers `true` at once, and from
  ## then on the frames show the meshes of `Scene` too. After `vulkan(false)`
  ## new frames show none, and the rest of them is the same.
  def vulkan(on: Bool) -> Bool

  ## Shows or hides the phone's keyboard. Call it with `true` each time the
  ## cursor is put somewhere, also when the keyboard is open: the next word
  ## starts there. The user may close it with the back button, which is then
  ## not a Back.
  def keyboard(open: Bool) -> Void

  ## Starts a frame that is a tree of Android's own widgets in place of
  ## shapes, and gives its version. `heard` is the number of the last value
  ## that the program has answered. `boards/android/ui.agc` is the module for it.
  def tree(heard: Int) -> Int

  ## A frame with the last tree again, under a new version that it gives.
  def same_tree(heard: Int) -> Int

  ## The next widget of the tree, each one before its children; `pkg/ui/wire`
  ## has the numbers. RUNTIME-HOST for one that does not fit where it is, or
  ## past 2,000 widgets, 256 KiB of text or 14 levels.
  def widget(kind: Int, flags: Int, value: Int, children: Int, texts: List[String]) -> Void
end
