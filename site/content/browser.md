---
title: The browser
weight: 4
description: Run an Agentica program in a web page, also one that draws with Canvas.
---

A page can load the VM and one compiled program. The page shows what the
program prints, and what it draws with `Canvas`.

## Run a program

From a checkout of agentica-micro, with Rust, [just](https://just.systems) and
python3:

```sh
agentica compile prog.agc -o prog.agcb
just browser prog.agcb
```

The recipe builds the page in `target/browser` and serves it on port 8080, to
this machine and to the local network. Another port goes after the program:
`just browser prog.agcb 9000`. The files of that folder are the whole page, so
any web server can serve them.

## What works

- Tasks, channels and timers. The program has a heap of 256 MiB at most, no
  standard input and no network.
- `Canvas` draws with the [GPU](#webgpu-and-webgl2): shapes, images, sheets,
  layers and texts. What it cannot draw is left out, with a warning in the
  console. The calls are those of
  [`canvas/src/canvas.agc`](https://github.com/agentica-lang/agentica-micro/blob/main/canvas/src/canvas.agc),
  explained in [Android](android/index.md#canvas).
- `Scene` draws simple 3D under the shapes of `Canvas`, as [on
  Android](android/index.md#vulkan-and-3d), with the GPU of the page in place of
  Vulkan. A program asks for it in the same way: `AndroidCanvas.vulkan(true)`
  answers `true`, and then `Scene.available` is `true`.
- `Canvas.load` reads the pictures of the folder `assets` beside the program.
- `Store` keeps values and files between runs, and reads the files of `assets`:
  see [below](#store).
- `Sound` plays clips and music from `assets`: see [below](#sound).
- `Phone` does what the browser lets a page do: see [below](#phone).
- Touches, a pen, the mouse and a keyboard give the events of `Canvas`. Escape
  is `Event.Back`.
- [`Link`](getting-started.md#using-several-cores) runs other VMs at the same
  time, each in a Web Worker with its own heap of 256 MiB. The web server needs
  no special headers.
- The last frame stays when the program ends or fails. The page keeps the last
  1 MiB of the output.

## What does not

- The keyboard of a phone does not open, and the accent of a dead key is lost
  ([#237](https://github.com/agentica-lang/agentica-micro/issues/237)).
- The wheel, the other buttons of the mouse and a mouse with no button down give
  no event.
- A program that draws stands still while its page is hidden, as an app on
  Android: see [below](#a-page-of-your-own).
- `AndroidCanvas.keyboard` does nothing.
- There are no widgets. A program of the UI kit starts, and its first tree fails
  with `RUNTIME-HOST`.
- A program that calls `Gamepad` or `NetRandom` does not start: the page shows
  `invalid bytecode: unknown builtin` and the name of the call.

## A page of your own

`index.html` is small, and a copy with changes can take its place. It keeps the
elements `view`, `output` and `cut`, their styles, and the script `micro.js`.

While the page is hidden, a program that draws stands still, with all its VMs
and its sound. It goes on when the page is seen again. Time goes on meanwhile,
as on Android: `Time.monotonic_ms` counts it, and a `Task.sleep` or a
`Link.recv` whose time is over ends at once, or with the message that had come.
A program that draws nothing goes on in a hidden page.

The page can ask for the same with `hold`, for any program. This one holds it
while the phone is upright. The message covers the canvas, which is fixed over
the whole page and keeps the last frame:

```html
<style>
  #turn {
    position: fixed; inset: 0; z-index: 1; margin: 0; padding-top: 45vh;
    text-align: center; color: CanvasText; background: Canvas;
  }
</style>
<p id="turn" hidden>Turn your phone.</p>
<script type="module">
  import { hold } from "./micro.js";
  const upright = matchMedia("(orientation: portrait)");
  function look() {
    document.getElementById("turn").hidden = !upright.matches;
    hold(upright.matches);
  }
  upright.addEventListener("change", look);
  look();
</script>
```

- `hold(true)` may come before the program is loaded: then it does not start.
  `hold(false)` lets it go on once the page is seen too.
- The touches and keys that come while it is held are not for the program. A
  finger that was down ends, as when the page is hidden.
- Import `micro.js` with the same address as the script of the page, or the
  program runs twice.

## WebGPU and WebGL2

The page draws with WebGPU where the browser has it, and with WebGL2 where not.
The program does not see which one, and the picture is the same. The page
chooses when the program shows its first frame, and loads only the file of the
one that it tries.

- Browsers have WebGPU only on HTTPS and on `localhost`. A page on plain HTTP of
  the local network draws with WebGL2.
- WebGL2 draws too when the browser gives no GPU for WebGPU, or only one of
  software, or does not answer in 3 seconds. The console says why.
- `?gpu=webgl` at the end of the address of the page asks for WebGL2, for a
  device where WebGPU draws something wrong. `?gpu=webgpu` takes a WebGPU of
  software too.
- When the browser takes the GPU away, the page asks for another one and shows
  the last frame again. A hidden page waits until it is seen. After four
  failures in a row, WebGL2 goes on, and a copy of the element `view` takes its
  place: a page of your own must find it again.
- Chromium gives no GPU to a site for two minutes when its GPU process crashed
  twice in that time. The program goes on meanwhile with no picture, and the
  page asks again until there is one. A page that draws with WebGL2 when the
  second crash comes shows no picture until it is loaded again, while its
  program goes on.

## Store

The calls, the limits and the errors are those of
[Android](android/index.md#storage-and-sound). What is different:

- The browser keeps the data, in an IndexedDB of its own for each folder of the
  site. So two programs in `/one/` and `/two/` do not see the data of each
  other, and one that moves to another folder, host or port starts with none.
  This is no protection: any page of the same site can read it.
- A write is in that storage when its call returns, whole. The task waits for
  some milliseconds, and the other tasks go on. A write whose task is cancelled
  meanwhile may still be done.
- The browser works on 4 MiB of `Store` at a time. A call past that waits for its
  turn, and what it writes is meanwhile in the heap of the program. A call that
  finds no room there gives the error `no memory for what is kept`.
- A file may have the name of a folder that is in the name of another one, which
  Android refuses.
- With the page open in two tabs, the last write to a key or a file stays.
- The browser may drop the data when the disk is full or the site is not used
  for long, and the user can clear it. A private window forgets it at its end.
- When the browser keeps nothing, or has no more room, a write gives the error
  `the store could not do that`, and so does a read of a file. `Store.get`, which
  has no `Result`, fails with `RUNTIME-HOST`.

## Sound

The calls, the limits and the errors are those of
[`sound.agc`](https://github.com/agentica-lang/agentica-micro/blob/main/boards/android/sound.agc).
What is different:

- Browsers let nothing sound before the user presses a key or a button of the
  mouse, or lifts a finger. Shift, Ctrl, Alt and the like alone do not count,
  nor does Escape. The calls work before that, and the program need not do
  anything. The music starts then, from its start, and the clips that were
  played before are not heard.
- All goes silent while the page is hidden, also when the program draws nothing,
  and goes on when it is seen again. A clip that is played meanwhile is not
  heard.
- `load` and `play_music` wait for the network, and the other tasks go on.
  `load` waits until the clip is decoded. `play_music` waits until the web
  server has said how long the file is, or for the whole file when it does not
  say it. Until then the music there was goes on.
- A `load` whose task is cancelled counts as one of the 16 clips until its file
  has come. A `play_music` that is cancelled still plays.
- After a call on an iPhone the music may stay silent until the next touch.
- A program that first calls `Sound` after the touch may stay silent in Safari
  until the next one. Safari was not tried.
- The track is decoded whole, in the memory of the browser: about 22 MB for each
  minute. A long one may end the page on a phone. Repeated, it has no gap, with
  OGG, with WAV, and with an MP3 that has the LAME tag. An OGG file of about a
  second or less may lose its last milliseconds in Chrome.
- Which files play is up to the browser: Chrome takes WAV, OGG and MP3. Safari
  and Firefox were not tried.
- Where the browser gives no audio at all, `load` and `play_music` fail with
  `RUNTIME-HOST`.

## Phone

The limits are those of
[`phone.agc`](https://github.com/agentica-lang/agentica-micro/blob/main/boards/android/phone.agc).
What the browser lacks or refuses does nothing, as on a phone.

- `language` is the first language of the browser, written as on Android. Chinese
  has its script: `zh-Hant-TW` for the `zh-TW` of a browser.
- `open_url` opens another tab. Browsers block it, and `share_text`, without a
  touch or a key just before. By the rules of browsers a touch counts once the
  finger is lifted, so a call on `Event.Up` is safer than one on `Event.Down`.
  Safari was not tried. A link starts with its scheme in small letters;
  `javascript:`, `data:`, `blob:`, `file:` and `about:` never open.
- `share_text` and `clipboard_set` need HTTPS or `localhost`, and not every
  browser can share or vibrate.
- `clipboard_get` is always `none`. A paste is an `Event.Text`.
- `sensors` gives no readings.

## Link

The programs are those of [Android](android/index.md#link), with these
differences:

- Only the first VM starts others, up to 15 at a time. In a child, `Link.start`
  gives an error.
- A child prints in the page. It has `Link`, the clock and its heap, and a call
  of `Canvas` there fails with `RUNTIME-HOST`.
- The children stand still when the first VM does: while the page
  [is hidden or held](#a-page-of-your-own). A turn that runs at that time ends
  first, and what they told and printed by then still comes.
- A child that the browser ends with no error, once it runs, gives
  `link.crashed` when the page comes from HTTPS or `localhost`. In Chromium all
  that it told comes first; other browsers were not tried. When it ends while it
  loads, or elsewhere, the page does not notice: a `recv` waits until its time
  is over.
- At the end of the program a child has 10 seconds to end. Then the page gives
  the exit code without it, and its last output is lost.
- Both VMs keep a copy of what waits, so a room takes four times its size in
  memory, outside of the heap of both.
