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

// The answer with a file of `assets`, or nothing when there is none.
export async function asset(name, signal) {
  const path = name.split("/").map(encodeURIComponent).join("/");
  const answer = await fetch(`assets/${path}`, { cache: "no-cache", signal });
  // A server may show what is in a folder.
  if (answer.status === 404 || answer.url.endsWith("/")) return;
  if (!answer.ok) throw new Error(`${name}: ${answer.status}`);
  return answer;
}

// How many bytes the file has, or nothing when only its end tells it: the length
// of a packed file is not that of its bytes.
export function lengthOf({ headers }) {
  if (headers.has("content-encoding") || !headers.has("content-length")) return;
  return Number(headers.get("content-length"));
}

async function get(name) {
  const answer = await asset(name);
  if (!answer) return { bounds: NO_ASSET };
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
      const asked = {};
      known.set(name, asked);
      get(name)
        .catch(() => ({ bounds: FAILED }))
        .then((picture) => {
          Object.assign(asked, picture);
          came();
        });
    }
    return "bounds" in known.get(name);
  }

  function pixels(name, out) {
    toWords(known.get(name).pixels, out);
    return out.length / 4;
  }

  return {
    ready,
    bounds: (name) => known.get(name).bounds,
    pixels,
    forget: (name) => known.delete(name),
  };
}
