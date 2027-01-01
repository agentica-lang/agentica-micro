# Simple 3D for the Android app (micro's android adapter): solid meshes with a
# color for each vertex, one sun and an ambient light. It draws with Vulkan
# only, or with WebGL2 in a web page, under what `Canvas` draws in the same
# frame, and `Canvas.present` shows both.
#
# A frame: `Canvas.clear(sky)`, which drops what the frame had, then the
# meshes, then the shapes and texts of `Canvas`, then `Canvas.present()`. The
# camera and the light stay from one frame to the next, and those of a frame
# are the last ones set before its `present`, also for what was drawn before.
# With no `clear` the sky is black. A frame of `AndroidCanvas.tree` takes no mesh.
#
# Colors are 0xAARRGGBB with an alpha of 0xFF: a mesh is solid. Another alpha
# is RUNTIME-HOST, as it may get a meaning later.
#
# The axes are those of glTF: y goes up, and with the camera in front of the
# scene (at a positive z) x goes right. The unit is up to the program: what is
# nearer to the camera than 0.1 or farther than 1000.0 is not drawn.

host module Scene
  resource Mesh

  # Whether a frame shows meshes. It is `true` from an `AndroidCanvas.vulkan(true)`
  # that answers `true` until Vulkan goes away: with `AndroidCanvas.vulkan(false)`, or
  # by itself when the device fails twice in a row, and it may be `true` again
  # when a hidden app comes back. A frame that Vulkan leaves to the Java
  # painter (see `AndroidCanvas.vulkan`) shows no meshes. It costs little: a program
  # with something else to show asks at each frame. A run may start before its
  # window is there, so ask Vulkan again for some frames.
  #
  # When a hidden app comes back it has no window for some frames. The program
  # goes on, and of the frames with meshes from then only the last one shows.
  #
  # In a web page it is the same call that asks, though WebGL2 draws the meshes:
  # `AndroidCanvas.vulkan(true)` answers `true` there. Only a `vulkan(false)`
  # makes this `false` again.
  #
  # `draw` and `part` are RUNTIME-HOST in a run where it was never `true`. If
  # Vulkan goes away later they go on with no error, and the frames show only
  # what `Canvas` drew.
  def available() -> Bool

  # A mesh from its bytes, with all numbers in little endian:
  #
  # - the number of vertices, 3 to 65,536, and the number of indexes, 3 to
  #   196,608, each a 32-bit integer;
  # - the vertices, 28 bytes each: the position and the normal, as x, y, z in
  #   32-bit floats, then red, green, blue and a byte of 255, which may get a
  #   meaning later;
  # - the indexes, 16 bits each: three for a triangle, which name its vertices
  #   counterclockwise as seen from outside. The back of a triangle is not
  #   drawn.
  #
  # The mesh turns around its 0, 0, 0: put there the joint of a part that
  # moves. A normal may have any length but 0.0.
  #
  # Make a mesh once and keep it. It goes away when the program drops it and no
  # frame shows it, so new ones need room next to those on the screen and those
  # of the frame that waits for it (see `Canvas.present`).
  #
  # RUNTIME-HOST for bytes that are not as above, for a number that is not
  # finite, an index past the last vertex, or past 256 meshes or 16 MiB of
  # them at a time.
  def mesh(data: Bytes) -> Mesh

  # Where the camera is, the point it looks at, and how many degrees it sees
  # from the bottom of the screen to its top, 1.0 to 170.0. A run starts with
  # 0, 5, 10, looking at 0, 0, 0, and 60 degrees. A camera that looks straight
  # down has -z at the top of the screen. RUNTIME-HOST for a camera that is at
  # the point it looks at, for other degrees, for a number that is not
  # finite, or for x, y, z past what a 32-bit float holds.
  def camera(x: Float, y: Float, z: Float, at_x: Float, at_y: Float, at_z: Float, degrees: Float) -> Void

  # The way the light of the sun goes, such as 0.0, -1.0, 0.0 at noon, its
  # color, and the color that lights every side. A run starts with
  # -1.0, -3.0, -2.0, 0xFFB0B0B0 and 0xFF606060. RUNTIME-HOST for a direction
  # with no length or a number that is not finite.
  def light(x: Float, y: Float, z: Float, sun: Int, ambient: Int) -> Void

  # Draws the mesh at x, y, z and gives the number of what it drew, for `part`
  # in this frame: it says nothing else but that it is never 0, and is of no
  # use in the next one.
  # The turns are in degrees: `yaw` around y, `pitch` around x and `roll`
  # around z, each counterclockwise as seen from the positive end of its axis.
  # `roll` is done first, then `pitch`, then `yaw`, so something that looks to
  # +z looks to +x with a yaw of 90.0, and down with a pitch of 90.0. `tint`
  # is multiplied into the colors.
  #
  # With a size of 0.0 or less, or a number that is not finite, neither it nor
  # the parts joined to it are drawn, and it is no error. RUNTIME-HOST past
  # 4,096 meshes in a frame.
  def draw(mesh: Mesh, x: Float, y: Float, z: Float, yaw: Float, pitch: Float, roll: Float, size: Float, tint: Int) -> Int

  # As `draw`, for a mesh that is joined to one already in this frame: the
  # place, the turns and the size are those in the space of `parent`, so what
  # moves the parent moves it too. A robot is a body with `draw`, an arm with
  # `part` at the shoulder, and a hand with `part` on the arm: one call for
  # each. RUNTIME-HOST for a `parent` that is not in this frame.
  def part(parent: Int, mesh: Mesh, x: Float, y: Float, z: Float, yaw: Float, pitch: Float, roll: Float, size: Float, tint: Int) -> Int
end
