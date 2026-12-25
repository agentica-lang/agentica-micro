// Writes the texts of `Canvas`, each one once, for the image that
// `src/painter.rs` keeps of them.
import { toWords } from "./pictures.js";

// Made for the first text: a program that only prints needs none.
let pen;
let last;

// The left, the top, the width and the height of the pixels of a text around
// its start on the baseline, and how far it goes.
export function measureText(text, size, color) {
  pen ??= new OffscreenCanvas(2048, 256).getContext("2d", { willReadFrequently: true });
  const font = `${size}px sans-serif`;
  pen.font = font;
  const box = pen.measureText(text);
  const [left, top, right, bottom] = [
    -box.actualBoundingBoxLeft,
    -box.actualBoundingBoxAscent,
    box.actualBoundingBoxRight,
    box.actualBoundingBoxDescent,
  ];
  // The soft edge of a letter may be out of its box.
  const start = [Math.floor(left) - 1, Math.floor(top) - 1];
  const empty = right <= left || bottom <= top;
  const width = empty ? 0 : Math.ceil(right) + 1 - start[0];
  const height = empty ? 0 : Math.ceil(bottom) + 1 - start[1];
  last = { text, font, color, start, width, height };
  return { sides: [...start, width, height], advance: box.width };
}

// The pixels of the one measured last.
export function textPixels(out) {
  const { text, font, color, start, width, height } = last;
  const { canvas } = pen;
  if (canvas.width < width) canvas.width = width;
  if (canvas.height < height) canvas.height = height;
  pen.clearRect(0, 0, width, height);
  pen.font = font;
  pen.fillStyle = `#${(color & 0xffffff).toString(16).padStart(6, "0")}`;
  pen.fillText(text, -start[0], -start[1]);
  toWords(pen.getImageData(0, 0, width, height).data, out);
}
