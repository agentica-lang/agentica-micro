## A 2D camera: world units to screen units by pan and zoom. The camera
## sits on the world point it shows in the middle of a view of `view_w` by
## `view_h` screen units, so `to_screen` and `to_world` are exact inverses.
## Pure data in, pure data out; the glue draws whatever the camera frames.

## A point in either space, as the caller reads it.
struct Point
  x: Float
  y: Float
end

## The rectangle of world a view shows.
struct Rect
  x: Float
  y: Float
  w: Float
  h: Float
end

## `min_zoom` must be positive and no more than `max_zoom`, and view
## sizes are clamped to 0 or more by `new_camera`/`resized`; the
## transforms divide by the zoom, so it must stay above 0.
struct Camera2D
  # The world point in the middle of the view.
  x: Float = 0.0
  y: Float = 0.0
  # Screen units per world unit. Kept between `min_zoom` and `max_zoom`.
  zoom: Float = 1.0
  min_zoom: Float = 0.1
  max_zoom: Float = 8.0
  view_w: Float = 0.0
  view_h: Float = 0.0
end

## A camera centered on the origin, showing a view of the given size.
## A negative side counts as 0.
def new_camera(view_w: Float, view_h: Float) -> Camera2D = Camera2D(view_w: side(view_w), view_h: side(view_h))

## The view changed size (a rotation, a keyboard): keep the center, take
## the new size, with a negative side counting as 0 as in `new_camera`.
## Read the screen again, then call this.
def resized(cam: Camera2D, view_w: Float, view_h: Float) -> Camera2D
  cam.with(view_w: side(view_w), view_h: side(view_h))
end

## Pan so the world point `x`, `y` is in the middle of the view.
def pan_to(cam: Camera2D, x: Float, y: Float) -> Camera2D = cam.with(x: x, y: y)

## Pan by a world delta.
def pan_by(cam: Camera2D, dx: Float, dy: Float) -> Camera2D = cam.with(x: cam.x + dx, y: cam.y + dy)

## Set the zoom, clamped to the camera's range. 1.0 is one to one. An
## inverted range (above) is read swapped, a range that starts at or
## below 0 clamps from its top, and a range with no positive end at
## all falls back to the default 0.1 to 8.0, so the clamp never sees
## min above max or a non-positive zoom.
def zoomed(cam: Camera2D, zoom: Float) -> Camera2D
  lo = cam.min_zoom
  hi = cam.max_zoom
  if lo > hi
    lo = cam.max_zoom
    hi = cam.min_zoom
  end
  if hi <= 0.0
    lo = 0.1
    hi = 8.0
  elsif lo <= 0.0
    lo = hi
  end
  cam.with(zoom: zoom.clamp(lo, hi))
end

## Zoom by a factor (2.0 doubles what is on screen).
def zoom_by(cam: Camera2D, factor: Float) -> Camera2D = zoomed(cam, cam.zoom * factor)

## Drift the center toward a target: the gap closes exponentially at
## `rate` per second, `1 - exp(-rate*dt)` of it per step, so one step
## of `dt` lands where two of `dt/2` do, at any frame rate.
def follow(cam: Camera2D, x: Float, y: Float, rate: Float, dt: Float) -> Camera2D
  part = (1.0 - Math.exp(0.0 - rate * dt)).clamp(0.0, 1.0)
  cam.with(x: cam.x + (x - cam.x) * part, y: cam.y + (y - cam.y) * part)
end

## Keep the view inside a world rectangle: the center stops so no edge of
## the world shows, unless the world is smaller than the view, where it
## stays centered on the world.
def clamp_to(cam: Camera2D, left: Float, top: Float, width: Float, height: Float) -> Camera2D
  half_w = cam.view_w / cam.zoom / 2.0
  half_h = cam.view_h / cam.zoom / 2.0
  x = cam.x
  y = cam.y
  if width > half_w * 2.0
    x = x.clamp(left + half_w, left + width - half_w)
  else
    x = left + width / 2.0
  end
  if height > half_h * 2.0
    y = y.clamp(top + half_h, top + height - half_h)
  else
    y = top + height / 2.0
  end
  cam.with(x: x, y: y)
end

def to_screen(cam: Camera2D, x: Float, y: Float) -> Point
  Point(x: cam.view_w / 2.0 + (x - cam.x) * cam.zoom, y: cam.view_h / 2.0 + (y - cam.y) * cam.zoom)
end

def to_world(cam: Camera2D, x: Float, y: Float) -> Point
  Point(x: cam.x + (x - cam.view_w / 2.0) / cam.zoom, y: cam.y + (y - cam.view_h / 2.0) / cam.zoom)
end

## A world length as it measures on screen.
def size(cam: Camera2D, world: Float) -> Float = world * cam.zoom

## The world rectangle the view shows.
def visible(cam: Camera2D) -> Rect
  w = cam.view_w / cam.zoom
  h = cam.view_h / cam.zoom
  Rect(x: cam.x - w / 2.0, y: cam.y - h / 2.0, w: w, h: h)
end

## Does a world box (corner `x`, `y`, size `w` by `h`) touch the view, so
## it is worth drawing? Cheap culling for whatever the glue paints.
def visible_box?(cam: Camera2D, x: Float, y: Float, w: Float, h: Float) -> Bool
  view = visible(cam)
  x < view.x + view.w and x + w > view.x and y < view.y + view.h and y + h > view.y
end

## Does a world circle (center `x`, `y`, radius `r`) touch the view?
## The nearest point of the view to the center decides, so a circle
## past a corner counts only when it truly reaches the corner.
def visible_circle?(cam: Camera2D, x: Float, y: Float, r: Float) -> Bool
  if r < 0.0
    r = 0.0
  end
  view = visible(cam)
  nx = x.clamp(view.x, view.x + view.w)
  ny = y.clamp(view.y, view.y + view.h)
  dx = x - nx
  dy = y - ny
  dx * dx + dy * dy <= r * r
end

private

# A view side, clamped to 0 or more.
def side(value: Float) -> Float
  if value < 0.0
    0.0
  else
    value
  end
end
