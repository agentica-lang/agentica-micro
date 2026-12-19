# A tile map over a bundled PNG atlas (`assets/tiles.png`, 64x48: four
# columns of three 16-pixel tiles), drawn cell by cell through
# `Canvas.sprite_atlas`. The empty cells draw nothing.
#
# Recompile with the pinned agentica:
#   agentica compile fixtures/android/tiles.agc -o fixtures/android/tiles.agcb

import {Canvas} from "../../boards/android/canvas"
import TileMap from "../../boards/games/tilemap"

def main() -> Void
  atlas = Canvas.load("tiles.png")
  map = TileMap.from_tiles(
    4,
    3,
    32.0,
    32.0,
    [0, 1, 2, 3, 4, -1, 5, 6, 7, 8, -1, 11],
  )
  Canvas.clear(0xFF101018)
  TileMap.each(
    map,
    16.0,
    16.0,
    ->(placed) {
      rect = TileMap.atlas_rect(placed.tile, 4, 16, 16)
      Canvas.sprite_atlas(
        atlas,
        placed.x,
        placed.y,
        map.cell_w,
        map.cell_h,
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        0.0,
        0xFFFFFFFF,
      )
    },
  )
  Canvas.present()
  puts("tiles ok")
end
