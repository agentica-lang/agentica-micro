# Changelog

## [Unreleased]

### Added

- `Link` in the browser: a program starts other VMs, each in a Web Worker, with
  the calls that Linux and Android have.
- `Store` in the browser: values and files stay between runs, with the calls and
  the limits of Android.
- `Phone` and `AndroidCanvas` in the browser: a program for Android that calls
  them starts. `Phone` does what a page can, and there are no widgets.
- The page in the browser draws with WebGPU where the browser has it, and with
  WebGL2 where not. `?gpu=webgl` in its address asks for WebGL2.
- `Scene` in the browser: meshes under the shapes of `Canvas`.
  `AndroidCanvas.vulkan(true)` answers `true` there, though it is not Vulkan.
- `Sound` in the browser: clips and music from `assets`, with the calls and the
  limits of Android. What plays before the first touch or key is not heard, and
  the music starts with it.

### Changed

- In the browser `Canvas.load` of a folder that the web server lists gives
  `there is no bundled asset under that name`, and not that it is no PNG.

### Fixed

- On Android the first `Link.send` or `Link.recv` after the app was hidden has
  all its time. It gave `link.timeout` at once when the app was hidden for
  longer than that.

## [0.11.0] - 2026-12-31

### Added

- `Gamepad` on Android reads up to four game controllers: which are connected,
  their buttons and their axes (`boards/android/gamepad.agc`).

### Changed

- On Android a button of a game controller no longer arrives as `Event.Back`
  while a program draws with `Canvas`, nor closes the screen of a program that
  failed. On a screen of the UI kit it still does.

## [0.10.0] - 2026-12-30

### Added

- `Phone.language()` on Android gives the language that the user wants, as a
  tag such as `pt-BR` (`boards/android/phone.agc`).

## [0.9.0] - 2026-12-30

### Added

- `MICRO_APP_CATEGORY=game` marks the app of `just android` as a game: Android
  16 then keeps its `MICRO_APP_ORIENTATION` on a large screen too.

### Changed

- The app bundle of `just android-bundle` has the names of the functions of the
  VM, so the crash reports of Google Play show them. The app on a phone does not
  grow.
- `just android` and `just android-bundle` need `agentica` on the `PATH`, or its
  path in `AGENTICA`: 0.49.0 or newer.

## [0.8.1] - 2026-12-28

### Changed

- With `AndroidCanvas.vulkan`, a lost surface or device, a frame that does not
  end in time or a lack of memory no longer hands the screen to the Java painter
  at once: Vulkan starts again, with the meshes and images, and only a second
  failure in a row turns it off. Then it may turn on again by itself when the
  app has a new window, as after it was hidden. After any other failure it waits
  until the program asks, as before.
- With `AndroidCanvas.vulkan`, `adb logcat -s agentica` has the GPU, its driver
  and its version of Vulkan at the start, and the call and the result of Vulkan
  in the reason when the Java painter takes over.

## [0.8.0] - 2026-12-28

### Added

- `just android-bundle PROGRAM.agcb` builds an Android app bundle (`.aab`), the
  format that Google Play takes for new apps.
- `MICRO_APP_VERSION_CODE` and `MICRO_APP_VERSION` give the app of
  `just android` its version, and `MICRO_APP_KEY`, `MICRO_APP_KEY_ALIAS` and
  `MICRO_APP_KEY_PASS` sign it with a key of yours.
- `MICRO_APP_INTERNET=no` builds that app without the permission for the network.
- `MICRO_APP_ORIENTATION=landscape` or `portrait` keeps that app that way.

### Changed

- The Android app targets Android 16 (API 36), as Google Play asks. The build
  needs the platform `android-36`. Back reaches a program as before.

## [0.7.0] - 2026-12-26

### Added

- Programs run in the browser, also those that draw with `Canvas`.
  `just browser PROGRAM.agcb` serves a page with the program. The page shows what
  it prints and draws, and the last frame stays when it ends or fails. Tasks,
  channels and timers work; there is no stdin and no network.
- `Canvas` draws there with WebGL2: shapes, images, sheets, layers and texts.
  What it cannot draw is left out, with a warning in the console. `Canvas.load`
  reads the folder `assets` beside the program.
- `Canvas` hears touches, a pen, the mouse and a keyboard there, with Escape as
  `Event.Back`. A program that draws stands still while its page is hidden, as
  an app on Android. The keyboard of a phone does not open yet, and the accent of
  a dead key is lost ([#237]).

## [0.6.2] - 2026-12-25

### Changed

- With `AndroidCanvas.vulkan`, a frame that takes almost a refresh, or a bit
  more, no longer leaves the GPU idle until the next one is made. Such programs
  went at 39 to 51 frames a second on the phone tested and now go at 60, and a
  touch then shows some 25 ms later in them. A light program keeps one frame at
  a time, and its touches as they were.

## [0.6.1] - 2026-12-25

### Fixed

- With `AndroidCanvas.vulkan`, large shapes cost the GPU less than half as
  much: a translucent rect over the whole screen, with a menu of large boxes
  with round corners on it, took more than a refresh to draw. The picture is the
  same.
- With `AndroidCanvas.vulkan`, the next frame after a turn of the screen or
  after the app comes back is there in less than half the time. The first one of
  a start comes some 50 ms later.

## [0.6.0] - 2026-12-25

### Added

- Android `Scene` (`boards/android/scene.agc`): simple 3D with Vulkan. A
  program makes meshes from bytes, sets a camera and a light, and draws the
  meshes, also as parts joined to other ones, under what `Canvas` draws in the
  same frame. `Scene.available()` says whether the phone shows them. A program
  that does not use it draws as before.
- `MICRO_APP_ID` and `MICRO_APP_LABEL` give the app of `just android`,
  `android-run` and `profile-android` another id and name, so two programs can
  be on one phone, each with its own `Store`.
- `MICRO_APP_RES` gives that app a `res` folder of its own, with its icon.
- Android `Canvas.sheet(image, columns, cell, inset, size, foot)` and
  `Canvas.cell(sheet, index, x, y, scale, turn, tint)` draw a cell of an image
  by its number. The picture is that of `Canvas.sprite_atlas`, with less work
  for the program.
- Android `Canvas.record()` and `Canvas.keep()` record 2D drawings as a layer,
  and `Canvas.layer(layer, x, y, scale)` draws it, moved and scaled, with one
  call. What is off the screen is left out, so it suits a map.

### Changed

- Programs run faster, with the same steps and results. On an Android phone of
  2018 the benchmark programs take 24 to 74 % less time than with 0.5.0: 62 %
  less for one that draws with many small functions, 61 % less for calls, 44 %
  less for lists and 26 % less for strings.
- The `clones` and `drops` of `just profile` are lower: the numbers, Bools and
  nils that a function leaves in its registers when it ends do not count.
- The widgets of the Android UI kit come from the package `ui`, and its loop
  from `elm-loop`. agentica-tui is no longer needed: run `agentica install`
  again.
  `boards/android/ui.agc` gives the same names, and no program changes.
- **Breaking:** The five functions of `Canvas` that only Android has are now of
  `AndroidCanvas`, with the same arguments: `Canvas.vulkan`, `keyboard`, `tree`,
  `same_tree` and `widget` are `AndroidCanvas.vulkan` and so on. Write
  `Android.vulkan(true)` with
  `import {AndroidCanvas as Android} from "boards/android/canvas"`, by the path
  that you use for `Canvas` (`pkg/micro/boards/android/canvas` in a project
  that takes `micro`), or from `pkg/canvas-android/canvas` in one that has that
  package in its manifest. Compile again, also a program that only uses the UI
  kit.
- `Canvas` and `Event` are the package `canvas`, in this repository, and
  `AndroidCanvas` the package `canvas-android`. `boards/android/canvas.agc`
  gives all three, and needs both packages: a copy of it, or an import of it by
  path from outside the checkout, needs them in the manifest there.
- With `AndroidCanvas.vulkan`, texts are drawn in the order of the calls and
  no longer over all the shapes, and there is no limit of 64 in a frame. A
  frame that Vulkan cannot draw goes to the Java painter alone, and Vulkan
  draws the next one.

### Fixed

- Three values that `AndroidCanvas.vulkan` gave to Vulkan were wrong by its
  specification: the kind of the view of a screen image, the stage that waits
  for an uploaded image, and what happens to a stencil that is not there.
- With `AndroidCanvas.vulkan`, the last frame is drawn again after the app
  comes back or its size changes, and when Vulkan did not show it. A program
  that draws only when something happens had an empty screen.
- An Android program that goes on in a new activity, such as after a change of
  the font size, keeps Vulkan. The old activity, which may end later, no longer
  takes the window of the new one away.
- With `AndroidCanvas.vulkan`, a frame that goes to the Java painter and takes
  it long no longer shows after the next one of Vulkan, which now waits for it,
  a second at most. Before Android 12 that is so only for the time of the CPU.
- With `AndroidCanvas.vulkan`, a sprite with a negative width is mirrored in its
  place, from `x` to `x - w`, as with the Java painter. It was one width too far
  to the left.

## [0.5.0] - 2026-12-24

### Changed

- **Breaking:** Run bytecode from Agentica 0.49.0 (format 6); files from
  older releases are refused. Recompile every program made with an earlier
  release, also with 0.46.x to 0.48.x.
- **Breaking:** Android `Canvas.present` returns at once when the screen has
  taken the frame before, and waits only while that one still waits. A frame
  that takes a little longer than a refresh no longer costs two. This is for
  all apps, also with `Ui` and `Canvas.vulkan`. The new
  `Canvas.present_waits(true)` keeps the wait of before. What to check in an
  app:
  - one that moves things by a fixed step for each frame runs faster where
    it was missing refreshes: use the clock;
  - a touch may show one refresh later: `Canvas.present_waits(true)` avoids
    it;
  - one that makes a big image again for each frame needs room for one more
    of them within the 17 MiB;
  - `Canvas.vulkan(true)` waits until the screen has taken the frames from
    before it, and the other tasks run meanwhile: ask once, not for each
    frame;
  - one that calls `Canvas.event()` just after its only `present` may read
    `Idle` where the input used to have come: wait with `Canvas.wait`.
- **Breaking:** With Android `Canvas.vulkan`, a frame may have 64 texts and
  8 KiB of them, in place of 8 and 2 KiB, before the app goes back to the Java
  painter, and the log gives the real reason when it does. What to check in an
  app: one with 9 to 64 texts now stays on Vulkan, where the texts lie over
  all the shapes, so a panel or a fade drawn over a text no longer covers it.
- The drop of a value that holds no others, or that others still hold, no
  longer goes through the walk that frees deep values: the measured programs
  with many small structs and lists take about a fifth less time.
- The native binary, the WASI module and the Android library are built with
  fat LTO and one codegen unit: the files are 6 to 16% smaller, and the native
  binary runs about an eighth fewer instructions in the measured programs. The
  boards had both settings already.

### Added

- Android music: `Sound.play_music(name, volume, repeat)`,
  `Sound.music_volume(volume)`, `Sound.pause_music()`,
  `Sound.resume_music()` and `Sound.stop_music()`. One bundled track of at
  most 8 MiB, played once or in a loop and read as it plays, apart from the
  clips and streams of the effects, that pauses with the app.
- `just profile FILE` shows where a program spends its work on this VM: the
  steps and calls of each function, the opcodes and the pairs that follow each
  other, the values cloned and let go, and the time of each builtin. It is the
  Cargo feature `profile` of the native binary, off by default and at no cost
  then (the released binaries do not have it), and is turned on as in the C VM
  (`AGENTICA_VM_TRACE=profile`). `just profile FILE folded` gives the stacks
  for a flame graph.
- `just profile-android PROGRAM.agcb`: the same report of an app on the phone,
  or its stacks, for a window of time and for each VM, with the time that it
  worked and waited.

### Fixed

- With `Canvas.vulkan`, a frame presented just as the renderer looked for the
  end of the program could be lost.
- With `Canvas.vulkan` and the screen turned, the shapes and sprites were
  drawn turned and stretched, away from the texts and the touches, and at 30
  frames a second on the phone tested. They are now drawn right on every side,
  at the rate of the upright screen.

## [0.4.0] - 2026-12-20

### Added

- The `NetRandom` host module (`boards/net/random.agc`): `bytes(count)` gives
  exactly `count` unpredictable bytes (at most 64), registered by the hosted
  adapters (native, WASI and Android) and served where the target exposes
  `/dev/urandom`, refusing with `RUNTIME-HOST` past the cap or where no such
  source can be read in full. The `websocket-client-micro` fixture (`fixtures/net/ws_client.agc`)
  talks to the raw scripted peer (`fixtures/net/raw_peer.agc`) on the micro
  VM: handshake, masked sends echoed, close.

- `Canvas.sprite_atlas(image, x, y, w, h, src_x, src_y, src_w, src_h,
  rotation, tint)`: part of an image (an atlas cell) over the rectangle,
  turned by `rotation` degrees clockwise around its centre and multiplied
  by the tint `0xAARRGGBB` (RGB multiplies the image, A is the alpha;
  `0xFFFFFFFF` is identity). A source rect outside the image draws
  nothing. `Canvas.sprite` is unchanged: the whole image, unrotated and
  untinted.
- Every finger on the screen is followed (`Down`/`Move`/`Up` by pointer
  id), the app no longer locks to portrait (turning the phone resizes
  via `Event.Resize`, as before) and hides the system bars.
- Android `Ui.web(key, url, on_event, javascript)`: a web page widget whose
  events arrive as `Ui.WebEvent` (`Loaded(url)`, `Failed(url, error)`,
  `Message(text)`, `Title(text)`). JavaScript is off unless asked for, and
  only then can the page post a `Message` with `Agentica.postMessage`; file
  and content access stay off and mixed content is never allowed. Android's
  back button goes to the page while it can go back and has the focus
  (once tapped); otherwise it goes to the app as any back does. Recompile Android
  programs that use the UI kit.
- Android `Canvas.load(name) -> Image`: a PNG bundled in the app's
  assets, decoded unscaled with its alpha, counting toward the same
  17 MiB of images; path, header and sides are refused with
  `RUNTIME-HOST` before it is decoded. And the `tilemap` package
  (`pkg/tilemap/tilemap`, from agentica-lang/packages): a pure grid
  and atlas helpers over `Canvas.sprite_atlas`.
- Android `Sound.load(name) -> Clip`, `Sound.play(clip, volume, rate) -> Int`
  and `Sound.stop(stream)`: short sound effects from bundled assets through
  a SoundPool, mixed together, pausing with the app. Caps: 16 clips, a
  1 MiB and 10 second asset, 8 tracked streams, volume 0.0 to 1.0 and
  rate 0.5 to 2.0; past a cap the call fails with `RUNTIME-HOST`.
- Android `Phone` extras and their UI-kit form: `Ui.open_url(url, done)`,
  `Ui.share_text(text, done)`, `Ui.set_clipboard(text, done)`,
  `Ui.clipboard(to_msg)` and `Ui.vibrate(ms, done)` commands, and a
  `Ui.Sub.Sensors(to_msg)` subscription giving each accelerometer and
  gyroscope reading as a typed `Ui.Reading`. All permission-free; a text
  is at most 64 KiB and a vibration at most 10 seconds. The sensors pause
  with the app and resume only if still subscribed. `Canvas.Event`
  gains a `Sensor(kind, x, y, z)` variant, so Android programs that use
  Canvas must be recompiled.
- Android `Store` (`boards/android/store.agc`): values kept between
  runs (`Store.get`/`set`/`delete`), private files of the app as
  text or bytes, and bundled assets read as bytes. A key is 1 to
  256 bytes of any text (a `..` or a `\` in it is legal) and a
  value at most 64 KiB. A file or asset name is a relative path of
  1 to 256 bytes (no leading `/`, no `\`, no `..` or empty part),
  and a file or asset is at most 1 MiB. Past a limit the call fails
  before anything is written.
- Android `Canvas.vulkan(on) -> Bool`: an opt-in Vulkan backend for
  Canvas frames, asked for per run. Clears, rects, circles, lines,
  polygons and sprites (including atlas cells) present from a
  SurfaceView; a frame's texts go to a small overlay instead. A
  device with no Vulkan, or a frame the backend refuses, turns it
  off for the session and the Java painter draws the frame whole,
  so the same program runs either way.

### Changed

- GameKit moved out of this repo: the pure libraries that lived in
  `boards/games/` are now packages of agentica-lang/packages -
  `game-loop`, `camera-2d`, `collision-2d`, `animation`, `particles-2d`
  and `tilemap` pinned at their 0.1.0 tags in the root `agentica.toml`
  and imported as `pkg/<domain>/<module>`, with `pathfinding-2d`
  published alongside them for games to depend on directly.
  `boards/games/` is gone; the Canvas glue fixtures stay. The pinned
  `game-loop` also carries a guard from its packages pass: a hand-built
  Loop with a negative accumulator reads no steps owed and an alpha
  clamped to 0.0. Recompile Android programs that use the GameKit
  libraries.
- The Android app now builds its native library with LOAD segments
  aligned to at least 16 KB (`-Wl,-z,max-page-size=16384` for arm64 and
  x86_64), and the APK is aligned with `zipalign -P 16`, which aligns
  uncompressed native libraries; the libraries are stored compressed
  and extracted on install, so the segment alignment is what a 16 KB
  page phone loads. Both are checked in the build with `llvm-readelf`
  and `apksigner`. `targetSdkVersion` is now 35, verified on a
  16 KB-page emulator image.
- Android `Event.Down`, `Event.Move` and `Event.Up` carry the finger's
  pointer id as a first `Int` field (`Down(id, x, y)`; a touch the system
  takes away is `Up(id, -1.0, -1.0)` for each finger still down). The
  adapter refuses at startup a program compiled against the previous
  `boards/android/canvas.agc` when it links `Canvas.event` — even if it
  only ever reads `Back`, never a touch, because its touches have no
  pointer id. Recompile the program against the current
  `boards/android/canvas.agc` and rebuild the APK.
  Breaking: a frame now holds about 18,724 sprites (14 words each),
  down from 32,768.

## [0.4.0-beta.1] - 2026-12-18

### Added

- `std/http` client (`HttpWire.encode_request`, `read_response`, `chunked`,
  `chunk.bytes`, `chunk_read`, `clean_eof?`, `close_write`, `connect_context`,
  `idle?`, plus `Bytes.decode` and `String.encode`) behind the `http` feature:
  plain `http://` on the native command line, and `http://` and `https://` on
  Android.
- `UInt64`: constants, types, arithmetic and comparison opcodes (`ADD_U` to
  `LE_U`), `UInt64.*` builtins, `Int.to_uint64`/`to_uint64!`/`wrap_uint64`,
  `Float.to_bits64`/`from_bits64`, sorting, map and set keys, and JSON.
- Android programs support `Link` (`boards/link/link.agc`) with up to 16 VMs,
  each with a 256 MiB heap budget. The hub's Cores page compares 1, 2 and 4 VMs
  while animating.
- Android programs can connect over TLS as a client (`TLS.client_context`,
  `TLS.connect`, `TLS.alpn`), using the system trust store. The hub's Network
  page connects to `example.com:443` over TLS.
- The Linux CLI supports `Link` for starting VM threads and sending typed
  messages. Each VM has its own `--max-heap` budget.
- Android programs can connect and listen with `TCP`. The hub's Network
  page sends an HTTP request and shows the response line and elapsed time.
- `Canvas.image(columns, pixels, palette)` makes an image of the Android app
  from pixels, and `Canvas.sprite(image, x, y, w, h)` draws it as one shape
  with sharp pixels: a sprite, or the pixels of a fire or a small screen made
  again for each frame. The arcade draws with them.
- The `TCP` functions on the native command line, with the results and error
  texts of the C VM: connect, listen and accept, lines and bytes, time limits,
  and the write buffer (`TCP.write`, `write_bytes`, `flush`, `write_limit`). A
  socket closes when the task that opened it ends. The targets with no network
  give `RUNTIME-UNSUPPORTED-BUILTIN`.
- `fixtures/android/arcade.agc`: a pixel art shooter, a pixel fire, a 3D flame
  and a growing load, with the time that the VM takes for each frame.

## [0.3.0] - 2026-12-17

### Added

- An Android app (`crates/adapters/android`): `just android PROGRAM.agcb`
  builds an app around one program, which draws and reads touches through
  the new `Canvas` host module (`boards/android/canvas.agc`).
- Text input in `Canvas`: `keyboard(open)` shows or hides the phone's
  keyboard, the events `Text`, `Backspace` and `Enter` are what is typed, and
  `height()` ends above the keyboard while it is open.
- `Canvas.wait(ms)` waits for an event with no busy loop, and the event
  `Resize` tells of a new screen size.
- A UI kit for the Android app (`boards/android/ui.agc`): a program is a
  model, an `update` and a `view`, shown with Android's own widgets: text,
  buttons, switches, checkboxes, choices, sliders, progress bars, text fields,
  rows, columns, boxes, spacers and scrolls. Its loop is the one of
  agentica-tui, so a program that uses it needs `agentica install`.
  An app listens to a timer with `subscriptions` (`Ui.Sub.Tick`).
  `fixtures/android/storybook.agc` has a page for each widget, and the hub
  opens it.

### Known limits

- The Android app is for arm64 phones with memory pages of 4 KB. It is not
  built for those with pages of 16 KB.

## [0.3.0-beta.2] - 2026-12-17

### Changed

- **Breaking:** `Screen.load_gif(name)` replaces `Screen.open()` on the
  ESP32-S3 badge. The firmware embeds each GIF of `fixtures/esp32s3/gifs/`
  under its file stem (`demo.gif` is `"demo"`); an unknown name is an
  error.
- **Breaking:** Run bytecode from Agentica 0.46.0 (format 6). Recompile
  programs made with 0.45.x.
- **Breaking:** `String.from_bytes` gives `invalid UTF-8 at byte N` (was
  `invalid or incomplete UTF-8`) and `details["byte"]`, as the C VM 0.46.0
  does.

## [0.3.0-beta.1] - 2026-12-16

### Added

- The `Screen` host module on the ESP32-S3 badge
  (`boards/esp32s3/screen.agc`): plays the firmware's embedded GIF
  frame by frame (a key stops playback) and draws on the panel
  canvas (`line`, `rect`, `text`, `present`) with keyboard polling
  (`key`). The hub program (`fixtures/esp32s3/hub.agc`) demos the
  badge info page, the echo test, a spin animation and the GIF.
  Verified on the badge.

### Changed

- Run bytecode from Agentica 0.45.0 (the format is the same, 6). Recompile
  programs made with 0.44.0.

## [0.2.0] - 2026-12-14

### Added

- `Bytes` in the core profile: `String#bytes`, `Bytes.from_list`, `+`,
  `concat`, `length`, `[i]`, `slice`, `take`, `drop`, `index`, `to_i`,
  `to_a`, `==` and `String.from_bytes`, as the C VM of the pin gives them.
- An ESP32-S3 image for the AVM badge (`crates/adapters/esp32s3`): one
  embedded program, its output on the USB serial console, and the steps
  to back up, flash and restore the badge. It is checked in Espressif's
  QEMU (`just esp32s3-qemu-check`, local only). It has not run on real
  hardware yet (#16).
- Board adapters can register host module functions with
  `Vm::load_with_registry`. Calls accept and return scalars, lists, maps,
  optionals, results and non-generic structs and enums. Error results keep
  their details, causes and locations.
- Host module `resource` types cross as opaque handles. The board mints
  an id per resource and frees it when `Vm::take_releases()` reports the
  last program copy gone. A return holds at most one resource; a nested
  one fails at load with `LOAD-HOST-NESTED-RESOURCE`.
- A host function can park its task with `HostCall::Pending(ticket)`.
  The adapter wakes it later with `Vm::complete_host`. The registry's
  `on_cancel` hook, which parking needs, hears each cancelled wait at
  once, with the outcome the task never read. A resource in a
  completion comes back as one release; a cancel that reports it frees
  nothing.
- The `micro-board` crate gives boards a `Serial` host module (open,
  write, read with a timeout that parks the task, close), declared in
  `boards/qemu/serial.agc`, and `micro_board::drive` to run a program
  with it.
- `micro-board` adds a `Gpio` host module (open, set_output, write,
  read), declared in `boards/qemu/gpio.agc`. The QEMU board runs
  programs with `Serial` on its UARTs and `Gpio` on its two FPGA LEDs
  (output only); `just qemu-run` takes an input file for serial port 0.
- `Vm::host_open(ticket)` tells a board whether a parked or completed
  host call is still open, so it can drop what it keeps per ticket.

### Changed

- Run bytecode from Agentica 0.44.0. Recompile older programs.
- Reject unknown host module calls at load time with exit 2 and the
  function name and arity. Unused declarations still work.
- `String#length` no longer walks the text, and `at` and `slice` index an
  ASCII String by byte and any other from the nearest known place, so a
  loop over a String by index takes linear time.

### Fixed

- A resource that a function held is freed when the function returns (by
  a return, a tail call or into `map`), not when the caller next writes
  over that register.

### Known limits

- The ESP32-S3 badge build is checked in QEMU only. The run on real
  hardware is pending (#16).

## [0.1.1] - 2026-12-12

### Fixed

- The documentation site builds for each release.

## [0.1.0] - 2026-12-12

### Added

- Run Agentica bytecode on Linux x86_64 with heap and step limits.
- Run the same bytecode with a WASI preview 1 runtime.
- Try Cortex-M samples in QEMU with `just qemu`.
- Use cooperative tasks, channels and timers.
- Match 213 of 497 C VM 0.43.0 cases in the core profile.

### Known limits

- 234 cases fall outside the core profile and the loader refuses 50.
- All tasks share one scheduler on one thread.
- WASI can block when it writes task crash notices to standard error.

[Unreleased]:
  https://github.com/agentica-lang/agentica-micro/compare/0.11.0...HEAD
[0.11.0]:
  https://github.com/agentica-lang/agentica-micro/compare/0.10.0...0.11.0
[0.10.0]:
  https://github.com/agentica-lang/agentica-micro/compare/0.9.0...0.10.0
[0.9.0]:
  https://github.com/agentica-lang/agentica-micro/compare/0.8.1...0.9.0
[0.8.1]:
  https://github.com/agentica-lang/agentica-micro/compare/0.8.0...0.8.1
[0.8.0]:
  https://github.com/agentica-lang/agentica-micro/compare/0.7.0...0.8.0
[0.7.0]:
  https://github.com/agentica-lang/agentica-micro/compare/0.6.2...0.7.0
[0.6.2]:
  https://github.com/agentica-lang/agentica-micro/compare/0.6.1...0.6.2
[0.6.1]:
  https://github.com/agentica-lang/agentica-micro/compare/0.6.0...0.6.1
[0.6.0]:
  https://github.com/agentica-lang/agentica-micro/compare/0.5.0...0.6.0
[0.5.0]:
  https://github.com/agentica-lang/agentica-micro/compare/0.4.0...0.5.0
[0.4.0]:
  https://github.com/agentica-lang/agentica-micro/compare/0.4.0-beta.1...0.4.0
[0.4.0-beta.1]:
  https://github.com/agentica-lang/agentica-micro/compare/0.3.0...0.4.0-beta.1
[0.3.0]:
  https://github.com/agentica-lang/agentica-micro/compare/0.3.0-beta.2...0.3.0
[0.3.0-beta.2]:
  https://github.com/agentica-lang/agentica-micro/compare/0.3.0-beta.1...0.3.0-beta.2
[0.3.0-beta.1]:
  https://github.com/agentica-lang/agentica-micro/compare/0.2.0...0.3.0-beta.1
[0.2.0]:
  https://github.com/agentica-lang/agentica-micro/compare/0.1.1...0.2.0
[0.1.1]:
  https://github.com/agentica-lang/agentica-micro/compare/0.1.0...0.1.1
[0.1.0]: https://github.com/agentica-lang/agentica-micro/releases/tag/0.1.0
[#237]: https://github.com/agentica-lang/agentica-micro/issues/237
