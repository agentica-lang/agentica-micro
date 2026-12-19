## Overlap tests for boxes and circles, and a plain linear grid filter
## to find the pairs worth testing (fine for small scenes). Touching
## counts as overlap everywhere.
## Coordinates are whatever space the game keeps: boxes by their top left
## corner, circles by their center. Pure `Float` data in, `Bool` out.

struct Box
  x: Float
  y: Float
  w: Float
  h: Float
end

struct Circle
  x: Float
  y: Float
  r: Float
end

## One id filed under one cell. An id may appear in several entries.
struct Entry
  id: Int
  cx: Int
  cy: Int
end

## A grid of `cell` world units (`cell` must be above 0; `new_grid`
## enforces it). Entries are filed by the cells a shape covers; a
## query is a linear scan over the entries (dedup makes it cost
## O(n·k) for n entries over k cells), fine for small scenes.
struct Grid
  cell: Float = 64.0
  entries: List[Entry] = []
end

## The box of this size centered on `x`, `y`. A negative side counts
## as 0, as in every helper below.
def box_at(x: Float, y: Float, w: Float, h: Float) -> Box
  wide = w
  tall = h
  if wide < 0.0
    wide = 0.0
  end
  if tall < 0.0
    tall = 0.0
  end
  Box(x: x - wide / 2.0, y: y - tall / 2.0, w: wide, h: tall)
end

def circle_at(x: Float, y: Float, r: Float) -> Circle = Circle(x: x, y: y, r: r)

# Every helper here reads a box through `width`/`height` below, so a
# negative side counts as 0 instead of inverting the edges (a clamp
# with min above max would fail). `box_at` centers by the same sides.

def center_x(box: Box) -> Float = box.x + width(box) / 2.0

def center_y(box: Box) -> Float = box.y + height(box) / 2.0

def point_in_box?(x: Float, y: Float, box: Box) -> Bool
  x >= box.x and x <= box.x + width(box) and y >= box.y and y <= box.y + height(box)
end

def point_in_circle?(x: Float, y: Float, circle: Circle) -> Bool
  r = radius(circle)
  dist2(x, y, circle.x, circle.y) <= r * r
end

def boxes?(a: Box, b: Box) -> Bool
  a.x <= b.x + width(b) and a.x + width(a) >= b.x and a.y <= b.y + height(b) and a.y + height(a) >= b.y
end

def circles?(a: Circle, b: Circle) -> Bool
  reach = radius(a) + radius(b)
  dist2(a.x, a.y, b.x, b.y) <= reach * reach
end

## The nearest point of `box` to `x`, `y` (the point itself when inside).
def closest_in_box(x: Float, y: Float, box: Box) -> List[Float]
  [x.clamp(box.x, box.x + width(box)), y.clamp(box.y, box.y + height(box))]
end

def circle_box?(circle: Circle, box: Box) -> Bool
  r = radius(circle)
  near = closest_in_box(circle.x, circle.y, box)
  dist2(circle.x, circle.y, near[0], near[1]) <= r * r
end

def box_circle?(box: Box, circle: Circle) -> Bool = circle_box?(circle, box)

## Squared distance, for tests that never need the root.
def dist2(x1: Float, y1: Float, x2: Float, y2: Float) -> Float
  dx = x2 - x1
  dy = y2 - y1
  dx * dx + dy * dy
end

def dist(x1: Float, y1: Float, x2: Float, y2: Float) -> Float = Math.sqrt(dist2(x1, y1, x2, y2))

## The nearest point on the segment to `x`, `y`, as `[x, y]`.
def closest_on_segment(x1: Float, y1: Float, x2: Float, y2: Float, x: Float, y: Float) -> List[Float]
  dx = x2 - x1
  dy = y2 - y1
  length2 = dx * dx + dy * dy
  return [x1, y1] if length2 <= 0.0
  part = (((x - x1) * dx + (y - y1) * dy) / length2).clamp(0.0, 1.0)
  [x1 + dx * part, y1 + dy * part]
end

## Does the segment touch the circle? The small raycast: a shot, a swipe.
def segment_circle?(x1: Float, y1: Float, x2: Float, y2: Float, circle: Circle) -> Bool
  r = radius(circle)
  near = closest_on_segment(x1, y1, x2, y2, circle.x, circle.y)
  dist2(near[0], near[1], circle.x, circle.y) <= r * r
end

## Where a ray from `x`, `y` along the direction `dx`, `dy` first
## enters the box, as the parameter along that direction (with a unit
## direction, the Euclidean distance); `none` when it misses or
## starts inside.
def ray_box(x: Float, y: Float, dx: Float, dy: Float, box: Box) -> Optional[Float]
  return none if point_in_box?(x, y, box)
  hits: List[Float] = []
  if dx != 0.0
    hits = hits.push((box.x - x) / dx).push((box.x + width(box) - x) / dx)
  end
  if dy != 0.0
    hits = hits.push((box.y - y) / dy).push((box.y + height(box) - y) / dy)
  end
  best: Optional[Float] = none
  for t in hits
    if t > 0.0
      px = x + dx * t
      py = y + dy * t
      if px >= box.x and px <= box.x + width(box) and py >= box.y and py <= box.y + height(box)
        case best
          some(at) ->
            if t < at
              best = some(t)
            end
          none -> best = some(t)
        end
      end
    end
  end
  best
end

# ---- grid (linear candidate filter)

## A grid of `cell` units; a non-positive cell counts as the default.
def new_grid(cell: Float = 64.0) -> Grid
  if cell <= 0.0
    Grid(cell: 64.0)
  else
    Grid(cell: cell)
  end
end

def cell_of(grid: Grid, value: Float) -> Int
  n = (value / grid.cell).to_i!()
  if value < 0.0 and value != n.to_f * grid.cell
    n - 1
  else
    n
  end
end

## File `id` under every cell the box covers.
def insert_box(grid: Grid, id: Int, box: Box) -> Grid
  min_cy = cell_of(grid, box.y)
  max_cy = cell_of(grid, box.y + height(box))
  entries = grid.entries
  for cx in cell_of(grid, box.x)...(cell_of(grid, box.x + width(box)) + 1)
    for cy in min_cy...(max_cy + 1)
      entries = entries.push(Entry(id: id, cx: cx, cy: cy))
    end
  end
  grid.with(entries: entries)
end

## File `id` under every cell the circle covers, as `insert_box` does
## for its box. A circle filed only by its center (with `insert`) is
## missed by a query whose cells do not include that center cell.
def insert_circle(grid: Grid, id: Int, circle: Circle) -> Grid
  r = radius(circle)
  insert_box(grid, id, box_at(circle.x, circle.y, r * 2.0, r * 2.0))
end

## File `id` under the one cell of a point. Points only: a shape with
## extent files through `insert_box` or `insert_circle`.
def insert(grid: Grid, id: Int, x: Float, y: Float) -> Grid
  grid.with(entries: grid.entries.push(Entry(id: id, cx: cell_of(grid, x), cy: cell_of(grid, y))))
end

## Drop every entry; keep the cell size.
def clear_grid(grid: Grid) -> Grid = grid.with(entries: [])

## Ids filed in the cells the circle covers, each once, in file order.
## A candidate is not a hit: confirm with the overlap tests above.
def near_circle(grid: Grid, circle: Circle) -> List[Int]
  r = radius(circle)
  near_box(grid, box_at(circle.x, circle.y, r * 2.0, r * 2.0))
end

def near_box(grid: Grid, box: Box) -> List[Int]
  min_cx = cell_of(grid, box.x)
  max_cx = cell_of(grid, box.x + width(box))
  min_cy = cell_of(grid, box.y)
  max_cy = cell_of(grid, box.y + height(box))
  ids: List[Int] = []
  for entry in grid.entries
    if entry.cx >= min_cx and entry.cx <= max_cx
      if entry.cy >= min_cy and entry.cy <= max_cy
        if not has(ids, entry.id)
          ids = ids.push(entry.id)
        end
      end
    end
  end
  ids
end

private

# A circle radius, clamped to 0 or more: every circle helper and
# grid filing reads it from here, so insert and overlap agree.
def radius(circle: Circle) -> Float
  if circle.r > 0.0
    circle.r
  else
    0.0
  end
end

# A box side, clamped to 0 or more.
def width(box: Box) -> Float
  if box.w > 0.0
    box.w
  else
    0.0
  end
end

def height(box: Box) -> Float
  if box.h > 0.0
    box.h
  else
    0.0
  end
end

def has(ids: List[Int], id: Int) -> Bool
  for each in ids
    return true if each == id
  end
  false
end
