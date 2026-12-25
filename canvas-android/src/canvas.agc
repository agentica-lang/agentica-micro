## What the screen of the Android app (micro's android adapter) has beside the
## `Canvas` of the package `canvas`: Vulkan, the phone's keyboard, and a tree of
## Android's own widgets in place of shapes. It is the same screen: a frame is
## shown by `Canvas.present`, and the input comes from `Canvas.event`.

## The calls that only Android has.
host module AndroidCanvas
  ## The Vulkan backend, opt-in per case: `vulkan(true)` asks whether this
  ## device may draw the frame's shapes and sprites on Vulkan instead of
  ## the Java painter, and answers `false` (nothing changes) when it may
  ## not. `vulkan(false)` hands the screen back. Clears, rects, circles,
  ## lines, polygons and sprites draw there; text does not: the texts of a
  ## frame are drawn over all its shapes and sprites, whatever the order of
  ## the calls. There is room for 64 texts in a frame and 8 KiB of them, where
  ## each one takes its UTF-8 bytes and usually up to about 57 more (a
  ## coordinate that is almost zero may take some 23 of them by itself). A tree,
  ## or a frame the backend refuses, such as one with more texts, turns Vulkan
  ## off for the session and the Java painter draws that frame whole and the
  ## ones after it; `adb logcat -s agentica` says why.
  ##
  ## With Vulkan these frames are not shown either: one taken while the size
  ## changes, the app is being hidden, the GPU gives no image in time, or Vulkan
  ## fails while it draws it, and one presented just before `vulkan(false)`: turn
  ## it off, then draw.
  ##
  ## `vulkan(true)` waits until the screen has taken the frames from before it,
  ## so they are never refused: ask once, as a call for each frame waits for
  ## the screen each time. A `vulkan(false)` from another task meanwhile makes
  ## it answer `false`.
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
