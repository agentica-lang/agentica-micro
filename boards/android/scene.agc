# Simple 3D for the Android app (micro's android adapter): solid meshes with a
# color for each vertex, one sun and an ambient light. It draws with Vulkan
# only, under what `Canvas` draws in the same frame, and `Canvas.present`
# shows both.
#
# The app does not draw meshes yet: `available` is always `false`, and `draw`
# and `part` are RUNTIME-HOST. The rest is the contract they will have.
#
# A frame: `Canvas.clear(sky)`, which drops what the frame had, then the
# meshes, then the shapes and texts of `Canvas`, then `Canvas.present()`. The
# camera and the light stay from one frame to the next.
#
# The axes are those of glTF: y goes up, and with the camera in front of the
# scene (at a positive z) x goes right. The unit is up to the program: what is
# nearer to the camera than 0.1 or farther than 1000.0 is not drawn.

host module Scene
  resource Mesh

  # Whether a frame shows meshes. It is `true` from a `Canvas.vulkan(true)`
  # that answers `true` until Vulkan goes away: with `Canvas.vulkan(false)`, or
  # by itself, such as after a frame that Vulkan refuses. It costs little: a
  # program with something else to show asks at each frame. A run may start
  # before its window is there, so ask Vulkan again for some frames.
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
  #   32-bit floats, then red, green, blue and one unused byte;
  # - the indexes, 16 bits each: three for a triangle, which name its vertices
  #   counterclockwise as seen from outside. The back of a triangle is not
  #   drawn.
  #
  # The mesh turns around its 0, 0, 0: put there the joint of a part that
  # moves. Make a mesh once and keep it.
  #
  # RUNTIME-HOST for bytes that are not as above, for a number that is not
  # finite, a normal with no length, an index past the last vertex, or past
  # 256 meshes or 16 MiB of them at a time, with those that the frame on the
  # screen shows.
  def mesh(data: Bytes) -> Mesh

  # Where the camera is, the point it looks at, and how many degrees it sees
  # from the bottom of the screen to its top, 1.0 to 170.0. A run starts with
  # 0, 5, 10, looking at 0, 0, 0, and 60 degrees. A camera that looks straight
  # down has -z at the top of the screen. RUNTIME-HOST for a camera that is at
  # the point it looks at.
  def camera(x: Float, y: Float, z: Float, at_x: Float, at_y: Float, at_z: Float, degrees: Float) -> Void

  # The way the light of the sun goes, such as 0.0, -1.0, 0.0 at noon, its
  # color, and the color that lights every side. The alphas are not used.
  # RUNTIME-HOST for a direction with no length.
  def light(x: Float, y: Float, z: Float, sun: Int, ambient: Int) -> Void

  # Draws the mesh at x, y, z and gives its number in this frame, for `part`.
  # The turns are in degrees: `yaw` around y, `pitch` around x and `roll`
  # around z, each counterclockwise as seen from the positive end of its axis.
  # `roll` is done first, then `pitch`, then `yaw`, so something that looks to
  # +z looks to +x with a yaw of 90.0, and down with a pitch of 90.0. `tint`
  # is multiplied into the colors, and its alpha is not used: a mesh is solid.
  #
  # Nothing is drawn with a size of 0.0 or less, or with a number that is not
  # finite. RUNTIME-HOST past 4,096 meshes in a frame.
  def draw(mesh: Mesh, x: Float, y: Float, z: Float, yaw: Float, pitch: Float, roll: Float, size: Float, tint: Int) -> Int

  # As `draw`, for a mesh that is joined to one already in this frame: the
  # place, the turns and the size are those in the space of `parent`, so what
  # moves the parent moves it too. A robot is a body with `draw`, an arm with
  # `part` at the shoulder, and a hand with `part` on the arm: one call for
  # each. RUNTIME-HOST for a `parent` that is not in this frame.
  def part(parent: Int, mesh: Mesh, x: Float, y: Float, z: Float, yaw: Float, pitch: Float, roll: Float, size: Float, tint: Int) -> Int
end
