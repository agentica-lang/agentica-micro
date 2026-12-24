# A frame of a drawing: many small functions with several arguments each, that
# read nested structs and place shapes on a view. The shapes are added up.
struct Point
  x: Float
  y: Float
end

struct Color
  red: Float
  green: Float
  blue: Float
end

struct Style
  fill: Color
  edge: Color
  width: Float
end

struct Shape
  center: Point
  size: Point
  style: Style
  turn: Float
  layer: Int
end

struct Camera
  at: Point
  zoom: Float
end

struct View
  camera: Camera
  size: Point
end

def to_screen_x(view: View, x: Float) -> Float
  (x - view.camera.at.x) * view.camera.zoom + view.size.x * 0.5
end

def to_screen_y(view: View, y: Float) -> Float
  (y - view.camera.at.y) * view.camera.zoom + view.size.y * 0.5
end

def seen(view: View, x: Float, y: Float, half_x: Float, half_y: Float) -> Bool
  x + half_x > 0.0 && x - half_x < view.size.x && y + half_y > 0.0 && y - half_y < view.size.y
end

def tone(color: Color, light: Float) -> Float
  (color.red * 0.3 + color.green * 0.6 + color.blue * 0.1) * light
end

def rect(x: Float, y: Float, width: Float, height: Float, turn: Float, tone: Float) -> Float
  if width < 0.5 || height < 0.5
    return 0.0
  end
  (x * 0.001 + y * 0.002 + width * height * 0.0001 + turn) * tone
end

def line(x0: Float, y0: Float, x1: Float, y1: Float, width: Float, tone: Float) -> Float
  dx = x1 - x0
  dy = y1 - y0
  (dx * dx + dy * dy) * width * tone * 0.0001
end

def border(x: Float, y: Float, half_x: Float, half_y: Float, width: Float, tone: Float) -> Float
  top = line(x - half_x, y - half_y, x + half_x, y - half_y, width, tone)
  side = line(x + half_x, y - half_y, x + half_x, y + half_y, width, tone)
  (top + side) * 2.0
end

def shape(view: View, shape: Shape, light: Float) -> Float
  x = to_screen_x(view, shape.center.x)
  y = to_screen_y(view, shape.center.y)
  half_x = shape.size.x * view.camera.zoom * 0.5
  half_y = shape.size.y * view.camera.zoom * 0.5
  if !seen(view, x, y, half_x, half_y)
    return 0.0
  end
  body = rect(x, y, half_x * 2.0, half_y * 2.0, shape.turn, tone(shape.style.fill, light))
  if shape.style.width <= 0.0
    return body
  end
  edge = tone(shape.style.edge, light)
  body + border(x, y, half_x, half_y, shape.style.width * view.camera.zoom, edge)
end

def frame(view: View, shapes: List[Shape], light: Float) -> Float
  ink = 0.0
  i = 0
  while i < shapes.size
    ink += shape(view, shapes[i], light)
    i += 1
  end
  ink
end

def main() -> Void
  shapes = (0...120).map do |i|
    tint = (i % 7).to_f / 7.0
    fill = Color(red: tint, green: 0.5, blue: 1.0 - tint)
    edge = Color(red: 0.1, green: tint, blue: 0.2)
    Shape(
      center: Point(x: (i * 97 % 900).to_f, y: (i * 61 % 1500).to_f),
      size: Point(x: (i % 5 * 8 + 12).to_f, y: (i % 3 * 10 + 10).to_f),
      style: Style(fill: fill, edge: edge, width: (i % 3).to_f),
      turn: tint * 3.0,
      layer: i % 4,
    )
  end
  frames = 10 * (System.args.size + 1)
  ink = 0.0
  for n in 0...frames
    at = Point(x: 400.0 + (n % 50).to_f, y: 700.0)
    view = View(camera: Camera(at: at, zoom: 1.25), size: Point(x: 720.0, y: 1280.0))
    ink += frame(view, shapes, 0.9)
  end
  puts("draw #{frames}: #{(ink * 1000.0).round}")
end
