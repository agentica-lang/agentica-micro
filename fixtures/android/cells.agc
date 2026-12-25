# The same picture with `sprite_atlas` and with the cells of a sheet, a frame
# each. Then what draws nothing, the sheets that are refused, and how many a
# program may hold.
import {Canvas} from "../../boards/android/canvas"

COLORS = [0x00000000, 0xFFE0C040, 0xFF4080C0, 0xFFC05050, 0xFF50B070]

def tiles() -> Canvas.Image
  pixels = (0...512).map do |i| ((i % 32) / 8 + i / 256 + (i % 8 + (i / 32) % 8) / 5) % 5 end
  Canvas.image(32, Bytes.from_list(pixels).unwrap!, COLORS)
end

def refused(image: Canvas.Image, columns: Int, cell: Int, inset: Int, size: Float, foot: Float) -> Void
  puts(
    Task.await(
      Task.spawn do
        Canvas.sheet(image, columns, cell, inset, size, foot)
        ok(0)
      end,
    ),
  )
end

def atlas(image: Canvas.Image) -> Void
  Canvas.clear(0xFF203040)
  Canvas.sprite_atlas(image, 68.0, 68.0, 64.0, 64.0, 0, 0, 8, 8, 0.0, 0xFFFFFFFF)
  Canvas.sprite_atlas(image, 152.0, 52.0, -96.0, 96.0, 24, 8, 8, 8, 0.0, 0xFFFFFFFF)
  Canvas.sprite_atlas(image, 68.0, 188.0, 64.0, 64.0, 16, 8, 8, 8, 30.0, 0x80FF8040)
  Canvas.sprite_atlas(image, 76.0, 344.0, 48.0, 48.0, 9, 9, 6, 6, 0.0, 0xFFFFFFFF)
  Canvas.sprite_atlas(image, 152.0, 288.0, -96.0, 96.0, 25, 1, 6, 6, 90.0, 0xFFFFFFFF)
  Canvas.sprite_atlas(image, -63.0, 468.0, 64.0, 64.0, 8, 0, 8, 8, 0.0, 0xFFFFFFFF)
  Canvas.present()
end

# The image is dropped here, and the sheets go on with it.
def sheets() -> List[Canvas.Sheet]
  image = tiles()
  atlas(image)
  [Canvas.sheet(image, 4, 8, 0, 64.0, 0.5), Canvas.sheet(image, 4, 8, 1, 64.0, 1.0)]
end

def cells(whole: Canvas.Sheet, trimmed: Canvas.Sheet) -> Void
  Canvas.clear(0xFF203040)
  Canvas.cell(whole, 0, 100.0, 100.0, 1.0, 0.0, 0xFFFFFFFF)
  Canvas.cell(whole, 7, 200.0, 100.0, -1.5, 0.0, 0xFFFFFFFF)
  Canvas.cell(whole, 6, 100.0, 220.0, 1.0, 30.0, 0x80FF8040)
  Canvas.cell(trimmed, 5, 100.0, 400.0, 1.0, 0.0, 0xFFFFFFFF)
  Canvas.cell(trimmed, 3, 200.0, 400.0, -2.0, 90.0, 0xFFFFFFFF)
  Canvas.cell(whole, 1, -31.0, 500.0, 1.0, 0.0, 0xFFFFFFFF)
  Canvas.present()
end

def nothing(sheet: Canvas.Sheet, no_number: Float, endless: Float) -> Void
  Canvas.clear(0xFF203040)
  for index in [-1, 8, 4294967296]
    Canvas.cell(sheet, index, 100.0, 100.0, 1.0, 0.0, 0xFFFFFFFF)
  end
  Canvas.cell(sheet, 0, 100.0, 100.0, 0.0, 0.0, 0xFFFFFFFF)
  Canvas.cell(sheet, 0, no_number, 100.0, 1.0, 0.0, 0xFFFFFFFF)
  Canvas.cell(sheet, 0, 100.0, endless, 1.0, 0.0, 0xFFFFFFFF)
  Canvas.cell(sheet, 0, 100.0, 100.0, no_number, 0.0, 0xFFFFFFFF)
  Canvas.cell(sheet, 0, 100.0, 100.0, 1.0, endless, 0xFFFFFFFF)
  Canvas.cell(sheet, 0, -200.0, 100.0, 1.0, 0.0, 0xFFFFFFFF)
  Canvas.cell(sheet, 0, 100.0, 5000.0, 1.0, 0.0, 0xFFFFFFFF)
  Canvas.present()
end

def refusals(no_number: Float, endless: Float) -> Void
  image = tiles()
  for columns in [0, -1, 5]
    refused(image, columns, 8, 0, 64.0, 0.5)
  end
  for cell in [0, -8, 17, 4294967304]
    refused(image, 1, cell, 0, 64.0, 0.5)
  end
  for inset in [-1, 4]
    refused(image, 4, 8, inset, 64.0, 0.5)
  end
  for size in [0.0, -1.0, no_number, endless]
    refused(image, 4, 8, 0, size, 0.5)
  end
  refused(image, 4, 8, 0, 64.0, no_number)
end

def main() -> Void
  held = sheets()
  # What is dropped goes away at the end of a turn.
  Canvas.wait(0)
  cells(held[0], held[1])
  endless = 1.0e308 * 10.0
  nothing(held[0], endless - endless, endless)
  refusals(endless - endless, endless)
  image = tiles()
  while true
    held = held.push(Canvas.sheet(image, 4, 8, 0, 64.0, 0.5))
    if held.size == 1024
      puts("held 1024")
    end
  end
end
