// The PNGs of `Canvas.load`, from the folder `assets` beside the page.

const NO_ASSET = -1;
const NOT_PNG = -2;
const FAILED = -3;
const TOO_LARGE = -4;
const MAX_SIDE = 2048;

// Red, green, blue and alpha to the bytes of `0xAARRGGBB`.
export function toWords(pixels, out) {
  for (let at = 0; at < out.length; at += 4) {
    out[at] = pixels[at + 2];
    out[at + 1] = pixels[at + 1];
    out[at + 2] = pixels[at];
    out[at + 3] = pixels[at + 3];
  }
}

async function get(name) {
  const path = name.split("/").map(encodeURIComponent).join("/");
  const answer = await fetch(`assets/${path}`, { cache: "no-cache" });
  if (!answer.ok) return { bounds: answer.status === 404 ? NO_ASSET : FAILED };
  const file = await answer.arrayBuffer();
  const head = new DataView(file);
  const png = file.byteLength > 24 && head.getBigUint64(0) === 0x89504e470d0a1a0an;
  if (!png) return { bounds: NOT_PNG };
  const [width, height] = [head.getUint32(16), head.getUint32(20)];
  if (Math.max(width, height) > MAX_SIDE) return { bounds: TOO_LARGE };
  const picture = await createImageBitmap(new Blob([file]), { colorSpaceConversion: "none" });
  const pen = new OffscreenCanvas(width, height).getContext("2d");
  pen.drawImage(picture, 0, 0);
  const pixels = pen.getImageData(0, 0, width, height).data;
  return { bounds: (width << 12) | height, pixels };
}

// `came` is called when a picture is ready, or known to have failed.
export function pictures(came) {
  const known = new Map();

  function ready(name) {
    if (!known.has(name)) {
      known.set(name, undefined);
      get(name)
        .catch(() => ({ bounds: FAILED }))
        .then((picture) => {
          known.set(name, picture);
          came();
        });
    }
    return known.get(name) !== undefined;
  }

  function bounds(name) {
    const { bounds } = known.get(name);
    if (bounds < 0) known.delete(name);
    return bounds;
  }

  function pixels(name, out) {
    toWords(known.get(name).pixels, out);
    known.delete(name);
    return out.length / 4;
  }

  return { ready, bounds, pixels };
}
