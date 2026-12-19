## A grid of tiles over an atlas: which tile sits in each cell, and where
## each cell draws. Pure data in, pure data out; the glue owns the atlas
## image and paints through `each`, usually with `Canvas.sprite_atlas`
## and the rect `atlas_rect` cuts for the tile. A cell with tile -1 is
## empty and draws nothing, and reading outside the grid is empty too.

## The grid: `width` by `height` cells in row order, each drawn
## `cell_w` by `cell_h` screen units. `tiles` holds one tile index per
## cell; a map made by `new_map` or `from_tiles` has exactly
## `width * height` of them.
struct TileMap
  width: Int = 0
  height: Int = 0
  cell_w: Float = 0.0
  cell_h: Float = 0.0
  tiles: List[Int] = []
end

## One filled cell to draw: its tile, and the screen position of its
## top left corner.
struct Placed
  tile: Int = -1
  x: Float = 0.0
  y: Float = 0.0
end

## A rect of the atlas in pixels, for `Canvas.sprite_atlas`: its top
## left corner and its size.
struct AtlasRect
  x: Int = 0
  y: Int = 0
  w: Int = 0
  h: Int = 0
end

## A grid of `fill` in every cell (-1, empty, by default). A negative
## side is 0, so the grid is empty.
def new_map(width: Int, height: Int, cell_w: Float, cell_h: Float, fill: Int = -1) -> TileMap
  w = width
  if w < 0
    w = 0
  end
  h = height
  if h < 0
    h = 0
  end
  tiles: List[Int] = []
  for _ in 0...w * h
    tiles = tiles.push(fill)
  end
  TileMap(width: w, height: h, cell_w: cell_w, cell_h: cell_h, tiles: tiles)
end

## A grid from `tiles` in row order: short lists are padded with empty
## cells, long ones cut to the grid.
def from_tiles(width: Int, height: Int, cell_w: Float, cell_h: Float, tiles: List[Int]) -> TileMap
  map = new_map(width, height, cell_w, cell_h)
  kept: List[Int] = []
  for tile in tiles
    if kept.size < map.width * map.height
      kept = kept.push(tile)
    end
  end
  for _ in kept.size...map.width * map.height
    kept = kept.push(-1)
  end
  map.with(tiles: kept)
end

## The tile in the cell at column `x`, row `y`; -1 outside the grid.
def tile_at(map: TileMap, x: Int, y: Int) -> Int
  if x < 0 or y < 0 or x >= map.width or y >= map.height
    return -1
  end
  at = y * map.width + x
  if at >= map.tiles.size
    return -1
  end
  map.tiles[at]
end

## The map with the cell at column `x`, row `y` set to `tile`. A cell
## outside the grid leaves the map unchanged.
def with_tile(map: TileMap, x: Int, y: Int, tile: Int) -> TileMap
  if x < 0 or y < 0 or x >= map.width or y >= map.height
    return map
  end
  at = y * map.width + x
  tiles: List[Int] = []
  for index in 0...map.tiles.size
    if index == at
      tiles = tiles.push(tile)
    else
      tiles = tiles.push(map.tiles[index])
    end
  end
  map.with(tiles: tiles)
end

## The rect of tile `tile` in an atlas of `columns` cells of
## `cell_w` by `cell_h` pixels: reads across, then down. Tile -1 (and
## any negative tile) has an empty rect, which draws nothing.
def atlas_rect(tile: Int, columns: Int, cell_w: Int, cell_h: Int) -> AtlasRect
  if tile < 0
    return AtlasRect()
  end
  cols = columns
  if cols < 1
    cols = 1
  end
  AtlasRect(x: (tile % cols) * cell_w, y: (tile / cols) * cell_h, w: cell_w, h: cell_h)
end

## Call `draw` on every filled cell in row order, at the origin plus
## the cell's offset by `cell_w` and `cell_h`. The glue draws the atlas
## slice of `placed.tile` there; this module paints nothing.
def each(map: TileMap, origin_x: Float, origin_y: Float, draw: Fn[Placed, Void]) -> Void
  for row in 0...map.height
    for col in 0...map.width
      tile = tile_at(map, col, row)
      if tile >= 0
        draw.call(
          Placed(
            tile: tile,
            x: origin_x + col.to_f * map.cell_w,
            y: origin_y + row.to_f * map.cell_h,
          ),
        )
      end
    end
  end
end
