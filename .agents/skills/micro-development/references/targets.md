# Targets

An adapter implements the ports and owns the entry point, the wait and the
memory region. It uses `micro-vm` and `micro-ports` only (load through
`Vm::load`), plus `micro-board` for a board with its host modules (`qemu`), and
may dev-depend on `micro-testkit`. A
platform crate (a HAL, `wasm-bindgen`) belongs to the adapter. If logic is
copied between adapters, it belongs in the core or a port.

| Target | Rust target | Wait | Memory |
|---|---|---|---|
| `native` (desktop, CI) | host | `thread::sleep` or poll | system allocator, counting wrapper |
| `wasi` (first spike target; run under wasmtime) | `wasm32-wasip1` | `poll_oneoff` | same |
| `browser` | `wasm32-unknown-unknown` | JS event loop: turns for 8 ms, then a message or `setTimeout` | same |
| `esp32s3` (the AVM badge) | `xtensa-esp32s3-none-elf` (the `esp` toolchain) | spin until the deadline | static array under counting `TlsfHeap` |
| `pico` | `thumbv6m-none-eabi` (RP2040), `thumbv8m.main-none-eabihf` (RP2350) | `wfe` until the deadline | same |
| `qemu` (local emulation) | `thumbv6m-none-eabi` on `mps2-an385` (Cortex-M3) | semihosting clock / virtual advance | static array under counting `TlsfHeap` |
| `android` (an app) | `aarch64-linux-android` | condition variable: the deadline or the next frame | system allocator, counting wrapper |
| `ios` (an app) | `aarch64-apple-ios`, `aarch64-apple-ios-sim` | as `android` | same |

An adapter: reserves the region and installs the counting allocator that answers
`Memory::available()` (`unsafe` is allowed there and in one more place, below);
builds a `Host`; gets the `.agcb` bytes; sets `max_steps`; calls `Vm::load`,
then `run_to_end` with its own `wait`; maps `Exit` to the target's exit and
prints a diagnostic's `code`. Start with a host that prints, to get `hello`
running first. Put logic that cannot run on the host in a function over `Host`,
tested with `FakeHost`, and keep the entry point thin.

A board with a HAL crate or special toolchain moves to its own workspace under
`adapters/<board>/` (own `Cargo.toml` with `[workspace]`, `rust-toolchain.toml`,
`Cargo.lock`; path dependencies on the core; release profile `panic = "abort"`
and `overflow-checks = true`). The root `Cargo.toml` lists it in `exclude`; the
architecture test adds it to `EXCLUDED`, with its platform crates as
`EXTERNAL` rows of that crate, and `just test` fetches its sources (the test
runs `cargo tree` offline). A CI job builds it with its toolchain. Document
flashing here.

Every PR: `micro-vm` and `micro-value` build for `wasm32-wasip1` and for
`thumbv6m-none-eabi` (no `std`: it proves the core is `no_std`). A core crate
that `micro-vm` does not use yet is added to this list with its first code.

## Browser

`crates/adapters/browser/` is a module that `page/micro.js` loads: plain
JavaScript with no package, and no crate such as `wasm-bindgen`. The two sides
call each other with numbers and places in the memory of the module, in
`src/page.rs`, and for `Link` in `src/workers.rs`: no other file has `unsafe`. A
new call changes both sides. The memory moves when it grows, so JavaScript makes
its views again after each call. `Instant` and `SystemTime` panic on this
target: the time comes from the page.

`Canvas` draws with WebGPU (`page/webgpu.js`) or WebGL2 (`page/webgl.js`), with
the quads that Vulkan has and its shaders written again: change all three. Both
give the object with the calls of `Gpu` in `src/painter.rs`, and `page/gpu.js`
chooses at the first frame, as a canvas gives only one kind of context:
`webgpu.js` fails before it takes that of the canvas. It also counts the devices
that are lost one soon after another, and asks again, slower each time. At each
refresh of the screen the page paints the frame that waits and lets the program
go on. The last frame stays when the program ends or fails, and is painted again
when the window has other sides, as the browser then clears it. There is no
other painter, so a shape that cannot be drawn is left out with a warning in the
console, and the rest of the frame is there. When the browser takes the GPU away
and gives another one, the images go there again.

`page/input.js` gives the touches and the keys to the queue that Android uses.
`fingers.rs` of `micro-canvas` numbers the pointers: a touch, a pen while it
touches, and the mouse while its first button is down. Escape is `Event.Back`. A
program that draws stands still while its page is not seen, and the fingers that
were down end first. Not heard: what comes before the first frame, the other
buttons of a mouse (Android tells them as a finger), the wheel, a mouse with no
button down, and the accent of a dead key, whose letter comes plain. The button
Back of the browser leaves the page, and the keyboard of a phone does not open.

A 2D canvas writes each new text (`page/texts.js`) for the image of
`letters.rs`, 2,048 by 1,024 pixels of the screen. One that is larger is left
out, and so are those of a frame that have no room there together, with a warning
in the console.
`Canvas.load` cannot wait for the network, so its call is parked until
`page/pictures.js` has the picture, from `assets/` beside the page.

`Store` of `micro-hosted` has the limits and the answers for every target. Here
its calls are parked too (`src/store.rs`), until the transaction of
`page/store.js` is over: one in the IndexedDB of the folder of the page, opened
for each call. IndexedDB also works on plain HTTP, and a name goes there as
bytes.

`Sound` is of `micro-hosted` too. An adapter whose files answer at once gives it
all of `Ops`, as Android. Here there is only a `Player`, and `src/sound.rs`
parks `load` and `play_music` (`Sound::calls_with`). `page/sound.js` has one
`AudioContext`, which a touch or a key resumes and a hidden page suspends: its
time stands still, and the sounds with it. So music can be started at any time,
and a clip only when it can sound. A browser may refuse with no answer: the
clips that wait for it are dropped at the next touch, or after a second. There
is no `AudioWorklet`, as it needs HTTPS.

`Phone` is of `micro-hosted` too, and `page/phone.js` does what a page can.

`page/meshes.js`, and the end of `page/webgpu.js`, draw the meshes of `Scene`
before the quads, with the matrix and the shaders of Vulkan: only the last line
of the vertex shader turns the place into that of WebGL, or of WebGPU, whose
depth is that of Vulkan. Nothing is made before the first mesh. The bytes of a
mesh stay in the memory of the module, beside the heap of the program, and the
GPU has a copy from the first frame that shows it: so the limit of 16 MiB is 32
at most. `Painter` frees the copy at the first frame after the program and the
frames have dropped the mesh, and a new GPU gets those of the last frame from
the module, also while the page is held. `AndroidCanvas.vulkan` is a switch in
`window.rs`: a frame that is presented while it is off loses its meshes.

`page/workers.js` starts the children of `Link` and `page/child.js` is one: a
Worker with the same module, where the calls of the screen throw. What they tell
is in `Told` of `micro-link`, by its `Told::number`. `settle` of `micro.js` is
the one place that says whether the VMs stand still, and tells the children.

`just browser PROGRAM.agcb` serves a page with the program to the local network,
and `just browser-check` compares what the page shows in a headless Chrome: the
output, also of `fixtures/browser/link.agc` and its children, and of
`fixtures/browser/store.agc` when it runs again, what `phone.agc` asks of the
browser, pixels of
`fixtures/browser/scene.agc`, and what `fixtures/browser/input.agc` hears when
`input.py` touches and types through the DevTools protocol (`devtools.py`).
`solid.py` looks at the frames of `solid.agc`, which have meshes, and at
`fixtures/ios/scene.agc`, whose pixels must be those that Vulkan gives on iOS,
once with WebGL2 and once with WebGPU. `chosen.py` looks at which of the two
draws in which browser, and when a GPU is lost for good.
`sound.py` does the same with `fixtures/browser/sound.agc`, and reads which tones
go to the speakers from an `AnalyserNode`; the browser is mute. `still.py` hides
the page of `still.agc` behind another tab, or holds it, and looks that no VM
writes, and that of `early.agc`, which draws nothing until its page is hidden.
`fixtures/browser/bench.agcb` shows the frames a second of more and more shapes.
The output is in the page, over the lower part of the picture if there is one,
its last 1 MiB, and the exit code in `data-exit` of `#output`, or `failed` when
the page or the module stopped. The program has 256 MiB, no stdin and no
network.

## iOS

`crates/adapters/ios/` is a static library that `app/main.m` links; `src/app.rs`
has the calls between the two, and is the only file with `unsafe`. It has
`Canvas`, `AndroidCanvas`, `Scene`, `Store`, `Phone`, `Sound` and `Link`: a
program that calls another host module, such as `Gamepad`, does not load. Vulkan
is on from the start, and nothing else draws. So `AndroidCanvas.vulkan` answers
what it is asked and changes nothing, `keyboard` does nothing, the calls of a
tree fail, and a text or a polygon that it cannot draw is left out of the frame,
as in the browser, with one line in the log for each kind. A frame that it
refuses for another reason, such as an image it does not hold, is dropped, with
one line and the reason in the next one. A clear with an alpha is drawn over
what the frame has, which starts black; Java draws it over the frame before.
Built with the SDK of iOS 27, the app does not start without the scene manifest
of `Info.plist`.

`MICRO_APP_ORIENTATION` says how `just ios` lets the app turn, with the words of
Android, but it is never upside down: there `portrait` is either way up. The
program has the whole screen, also under the camera, as with Android 15 and
later (before, Android leaves black beside it). The status bar is hidden, and
the home indicator hides itself. A turn is a new size of the view, which goes
first to `Window`, for `Event.Resize`, and then to the renderer, which makes new
images and draws the last frame in them, by the points of the old size, until
the program draws. Fingers stay down unless iOS takes them. `drawableSize` is of
the renderer's thread alone, as MoltenVK sets it with each swapchain, to the
bounds that the layer has then. The picture of a program that is over stays
whole in the middle, with black around, as nobody draws it again.

In the background iOS refuses the work of the GPU, MoltenVK then loses its
device, and a second loss within 10 seconds ends the program. So
`sceneDidEnterBackground` does what Android does when the app is hidden
(`micro_ios_hide`): all fingers end with `Up(id, -1.0, -1.0)`, the program
stands still from its next turn on, and the renderer finishes its frame and
gives the layer back. This blocks the main thread for 2 seconds at most; a frame
that takes longer costs one new device on the way back. Once the app is active
the renderer gets the layer again and draws the last frame, and the program goes
on. An app that is only inactive, as under the control centre, goes on drawing:
the GPU is refused only in the background. The program has no event for this.
Its clock ran meanwhile, but not while the phone slept, as on Android: a timer
that is due fires at once. When the program is over there is no renderer, and
its picture stays in the layer.

Core Text writes each new text for the image of `letters.rs`, with the font of
the system in its regular weight, as on Android. There that is Roboto and here
San Francisco, so a text has another width: place it by its `anchor`. A text
that is larger than the image is left out, and so are those of a frame that have
no room there together. The two functions are in `main.m`, where the headers of
Apple check the calls, and they keep no text: the thread of the renderer makes
each line, draws it and lets it go. The font has its size in points and Core
Graphics scales it, as the letters of a small text have other shapes.

`Canvas.load` takes PNGs from the folder `assets` beside the program, which
`just ios` copies into the app. As on Android it decodes on the thread of the
program, which waits, so a load is never parked nor canceled half way, and iOS
may stop the app in the middle of one: nothing else waits for it. Rust reads the
sides and refuses a file before Image I/O sees it, so a JPEG or a WebP is no
picture here either. A picture with a color profile comes in sRGB, and the
numbers of one without a profile stay. Image I/O gives most pictures with the
alpha in the colors, so a color rounds: by 1 at half its alpha, by up to 4 at an
eighth. On Android it does not. A file that ends too soon gives the rows that it
has, as on Android, and the others are clear, or black in a picture with no
alpha. It is refused when Image I/O gives none of its pixels, which it does with
no error, as for a small file whose only chunk of pixels is cut: so `main.m`
asks for them before it draws. Image I/O puts the alphas of a palette (`tRNS`)
twice in the colors when it has less than 8 bits. So `pictures.rs` makes two
pictures of such a file with no alphas, its colors and its alphas as grays, and
decodes both: these colors do not round. The rows that a palette has not are of
its first color. The disk of a phone tells `a.png` from `A.png`, that of a Mac
with the simulator often does not.

`Store` is files in the folder `store` of Application Support
(`src/store.rs`): iOS does not delete those by itself, and as on Android no
backup has them. They can be read and written from the first unlock after a
start of the phone, also while it is locked. A write goes to the file `new`, is
synced and then takes the place of the old one, so it is whole or not there when
iOS ends the app in the middle; the next write uses `new` again. The name of a
file there is the one of the program in hexadecimal numbers, as the disk of a
simulator takes `a` and `A`, or two forms of `é`, for one file. A file is in the
folders of its name, so `a/b` is refused where `a` is a file, as on Android. The
names of assets are those of the disk.

`Phone` is in `main.m`, and the main thread never waits for it. `open_url` takes
a scheme in small letters, as in the browser, and not `app-settings:`;
`phone.rs` writes in numbers what a URL cannot have, and the log says whether an
app opened it. The clipboard is used on the thread of the program, as
`UIPasteboard` is of no thread. iOS asks the user before an app reads what
another one copied: only the program waits for the answer, as in a picture that
loads, and the question is still there when the app was hidden and comes back.
Nothing tells a "no" from a failure, and a program may look in each frame. So a
text that iOS did not give is asked for again only after the background. Each
read before the app is first active waits for that, up to 5 seconds, and then
gives `none`. The simulator of Xcode 27 gives no text: its log says
`Prompting...` and no question shows. UIKit has one tap, of no length, in place
of a vibration. The sensors give nothing. `language` has the script of Chinese
and, unlike Android, no digits or calendar after the region.

`Sound` is one `AVAudioEngine` (`app/sound.m`), on a queue of its own, with 8
players for the clips. The first clip or track starts it, which takes one to two
seconds the first time, and only the queue waits for that. The program waits for
the decoding of a clip, as on Android, and while the queue did not take 16 clips
yet, for 3 seconds at most: one that loads and drops clips in a loop would fill
the memory. A play that waited in the queue for more than a quarter of a second
is not heard, with a line in the log, but for the newest one when the engine has
played no clip since it started: so a play right after the first load sounds,
once the engine runs. When AVFAudio throws, the log has `a sound is lost`, and
without an engine, also for no output, the next load, play or track makes it
again: at once after the first failure, and then every 2 seconds at most.

The music is an `AVAudioSourceNode`, which reads a ring of 1 to 2 seconds. A
timer on the queue decodes into it ten times a second, and the block that reads
it only copies: on the thread of the output there is no lock, memory,
Objective-C or decoder. When the ring is empty the log says `the music came
late`.

`src/sound.rs` makes the samples of both: an OGG with `micro-vorbis`, as iOS
opens none in the simulator up to 27.2, and a WAV or an MP3 with `AVAudioFile`.
A track repeats by what its file gives, so nothing is between its end and its
start. iOS gives an MP3 with the silence of its encoder: it is cut when the file
has the tag of LAME. An OGG whose decoder needs more than 1 MiB fails (the usual
encoder takes up to 223 KB for stereo). A sound has one or two channels and 4 to
192 kHz; Android takes more channels and lower rates. A clip stays as floats:
3.7 MiB for 10 seconds of stereo at 48 kHz.

The session is `ambient`, which Apple has for games whose sound is not the main
thing: it plays over the music of other apps, as on Android, and is silent with
the switch of the phone. In the background the engine stands still, and goes on
from there; a play that is asked for then is not heard later. After a call, for
another output, or when the media services started again there is a new engine:
the clips that sounded are over, and the music goes on from its place. Without
the headphones it goes on in the speaker. With no output, which AVFAudio takes
for a fault of the app, the program goes on in silence, and the log has `no
sound for now`.

`Link` is that of Android, with the threads of `micro_hosted::threads`
(`src/run.rs`). Only the first VM has the screen, `Store`, `Phone` and `Sound`.
A child stands still while the app is hidden. Each VM writes whole lines to
stdout, and the log has why a child failed and the tasks whose crash nobody
observed. The app says that the program ended once all children are over. On
Apple a `Mutex` or a `Condvar` of `std` takes its memory at its first use: one
that the VMs share is used once before they run, or a VM with a full heap would
abort there.

`just ios PROGRAM.agcb` builds `target/ios/iphonesimulator/AgenticaMicro.app` on
a Mac, and with `iphoneos` one for a phone, not signed. The output of the
program is on stdout and the log on stderr (`xcrun simctl launch --console`).
The first run downloads MoltenVK, whose version and hash are in the justfile;
its archive for iOS alone has no simulator, so it is the one for all. The app
has its license as `MoltenVK-LICENSE.txt`. Before a release the notices of the
libraries inside MoltenVK are still to be checked.

The Metal of the simulator stops an app that writes a texture in an argument
buffer, so `main.m` turns them off there, and only there, before Vulkan starts.

`just ios-simulator-check` runs `shapes`, `letters`, `still`, `scene`,
`pictures`, `kept`, `link`, `phone`, `sound` and `clips` of `fixtures/ios/` in a
simulator it makes and deletes, and compares pixels of the pictures; `ios.yml`
does it by hand and weekly. It hides `shapes`, `still`, `scene`, `pictures` and
`link` twice behind another app, and `sound` once. It kills `kept` while that
writes, and starts it again. It starts `phone` for each of its steps, in two
languages. `link` ends with a turn of the phone, while its children run. It
turns the phone too, with `devicectl`, or before Xcode 27 with the menu of the
Simulator. A picture is taken again until it matches, for 60 seconds. That shows
nothing where the picture must not change, so for `letters`, which stays
upright, an app that may turn opens over it first and must get the size of a
phone on its side. The simulator does not refuse the work of a hidden app but
leaves its frames waiting, so to see it refused needs `App::faults`, and a count
of the frames shows no fault. Nothing there touches the screen: the tests on the
PC start at `Window::touch`. Of `sound` the app writes what the output got to a
file, where `sound.py` finds the tones of each step, in their order; nobody
hears whether a speaker gives them. A slow machine is late for the output now
and then, also with one buffer and no work of ours: the clock of the output
jumps there, which the log has. The music loses nothing by that, and a clip
leaves out what nobody heard. The check makes the end of an interruption itself,
as nothing calls there. `sound` runs again with three calls of AVFAudio that
throw once, where all must sound the same, and with no output, where nothing may
hold the program. For a new picture look at it first, then write its `.pixels`,
for a text inside its thick strokes. The place of a pixel is that of an iPhone
17, with 3 in each point.

## ESP32-S3

`crates/adapters/esp32s3/` is its own workspace on pinned `esp-hal`, built with
espup's `esp` toolchain. `rust-toolchain.toml` can name only the channel
(`esp`), not its version: CI and the site page pin it. `cargo run` refuses to
flash. The panic handler is the second place `unsafe` is allowed: it opens the
console again with `Peripherals::steal` to print where the panic came from.
That is sound because the handler never returns, so the drivers made at boot
never touch those peripherals again. `just esp32s3` checks, tests and builds
the badge image; `just esp32s3-qemu-check` runs the goldens and
`fixtures/esp32s3/gifs.agc` under Espressif's QEMU. Tools, backup, flash and
restore: `docs/esp32s3.md` and the site page it points to.

## Android

`crates/adapters/android/` is a library that the app in `app/` loads. The VM
runs on its own thread; `src/surface.rs` is what it shares with the UI thread.
`Canvas.wait` parks like `present`: `run.rs` completes it when
`surface.rs` has an event or the time is up. It gives no event, so a cancel
loses none. A new size is an event too (`Resize`), kept until the program reads
it: one that comes between a read of the size and the wait is not missed.
The host modules `Canvas` and `AndroidCanvas` (the packages `canvas/` and
`canvas-android/` of this repository) write each frame as a list of words
(`canvas.rs` and `frame.rs` of `crates/adapters/canvas/`, and
`src/android_canvas.rs`) that `Frame.java` draws: change both together.
An image is named in the words by its number; `Images.java` asks for its colors
(`Native.image`) the first time a frame shows it, so `surface.rs` keeps the frame
on the screen. `Canvas.cell` writes the words of `sprite_atlas`, so the painters
know nothing of sheets, nor of layers: `layer.rs`, beside `frame.rs`, copies the
words of one into the frame. A new shape needs its length, its place and its
bounds there.
`unsafe` is allowed in `src/jni.rs` and, for the Vulkan backend, in the module
`renderer` of `crates/adapters/vulkan/` only. `just android PROGRAM.agcb` builds
the app around one program, with no Gradle, and `just android-run` opens it on
the connected phone; without a program both take the demo hub,
`fixtures/android/hub.agcb`. A failed program shows its diagnostic on the screen;
its output is in `adb logcat -s agentica`. The tests of
`cargo test -p micro-android -p micro-vulkan -p micro-canvas` cover all but the
Java and JNI sides. After a change of the Java or of the words of a frame, run
`just android-java-check`: `just android` only builds, and `just verify` has
neither, as they need the Android SDK and a JDK. CI runs both. The build is an
Agentica program, `scripts/android/`; `just android-build-test` tests its rules
(the settings, the manifest, the checks of the library) without those tools.

Where an app spends its work: `just profile-android PROGRAM.agcb` builds it
with the feature `profile`, opens it and prints what each VM did in 10 seconds.
For another moment, such as a match that is under way, open and close the
window by hand; the app goes on, and each window starts from zero:

```sh
app=${MICRO_APP_ID:-com.agenticalang.micro}
folder=/sdcard/Android/data/$app/files/profile
# before each window, here and on the phone: a file of an older one stays
rm -rf profile; adb shell "rm -rf $folder; mkdir -p $folder"
adb shell setprop debug.agentica.profile report  # or folded, folded:STEPS
adb shell setprop debug.agentica.profile off
sleep 1; adb pull $folder profile  # vm-1.txt is the app, the others are of Link
```

- The rows are those of `just profile` (`docs/design.md`, "The profile"). The
  first one has the time: `busy_ms` is that of the turns of the VM, and
  `wait_ms` the rest. A parked `Canvas.present` is in `wait_ms`: the `us` of its
  row is only the call.
- With VMs of `Link` there are no `clones` and `drops`: the process has one
  count for all of them.
- A VM that ends in a window writes its file then. Keep the app on the screen:
  hidden, its turns stand still and count as busy.
- `adb logcat -s agentica` has the first row and the name of each file, or why
  it was not written. The rows are in files because the log cuts long lines.

A frame is shapes or a tree of Android's own widgets, for the UI kit
(`boards/android/ui.agc`, over the package `ui`, so `agentica install`
comes before `agentica compile`). `pkg/ui/wire` gives each part a line,
`src/tree.rs` checks the tree and its limits, `Tree.java` reads it and
`Widgets.java` makes and updates the views, by their place in the tree. A press
comes back with the version of the tree that the finger came down on
(`Press.java`): the kit keeps the last 64, so a late press says what the user
saw and nothing else. Each draw after a message gives a new version, also when
the tree shows the same.

The user is ahead of the program, so a tree may come that has not seen the last
letter. Each value that a widget sends has a number, and a tree has the last one
the program answered: a widget takes the value of the tree only when all of its
own are answered and no finger is on it (`Echo.java`).

A new kind of widget is first a release of the package `ui` (`src/wire.agc`),
which numbers it, then changes `src/tree.rs`, `Tree.java` and
`Widgets.java`, and gets a part in `fixtures/android/widgets.agc` or
`values.agc` (those with a value) and a page in `storybook.agc`. The first tree of each is its `.frame`
(checked by `cargo test`) and its `.tree` (the same words read by `TreeCheck`,
in `just android-java-check`). `just android-check` checks the types of it all.

No test runs the views. On a phone, after a change of `Widgets.java` or
`MainActivity.java`, try with `widgets.agcb` and `values.agcb`:

- the storybook (`hub.agcb`, "Widgets"): each page, with the long text, the empty
  one, the disabled widget and the narrow one;
- a field: fast typing, an emoji, an accent, a suggestion picked in the middle
  of a word, a text that the program refuses, and the keyboard over it; a
  password shown while it is typed; a tap on free room that is in no scroll
  closes the keyboard;
- a switch dragged slowly while a timer makes trees;
- a slider dragged past what the program takes: it goes back when it is let go;
- a button held while its item, one that is not the last, goes away: the press
  is for that item;
- a row in a row, updated twice, and a cut text made shorter: each has its
  width again;
- rows and columns in turn, 14 levels: no freeze;
- a scroll that keeps its place when the tree changes;
- the app hidden and opened again, and an activity made again in the same
  process (`am start --activity-clear-task`): they show the last tree;
- a program that fails with widgets on the screen: it shows the failure.

A game controller goes from `Gamepads.java` to `src/gamepad.rs`, which has all
the rules and is tested in memory. On a phone, after a change of the Java, try
`fixtures/android/gamepad.agcb`: a short tap of each button and arrow, two at
once, the triggers, the controller switched off with a button down, and the app
hidden with one down. Back of the phone and a keyboard go on as before. With
`widgets.agcb` the controller moves over the widgets, presses them and goes
back.

The Vulkan backend (spike card #1946, Canvas backend card #1947)
presents `Canvas` frames from a SurfaceView under the screen, over
a swapchain the Rust render thread owns. It is a crate of its own,
`crates/adapters/vulkan/`. In this section `vulkan/`, `canvas/src/` and
`android/src/` are folders of `crates/adapters/`. Hand FFI to the NDK
`libvulkan.so` (`vulkan/src/lib.rs`), no new dependency (`ash` rejected:
approval and size for one swapchain, so only the tests have it). It knows
nothing of Java: `android/src/jni.rs` gives `gpu_window` the `Window`, the
`Frames` (which `Surface` is) and `App`, with the log and the pen of the texts.
A test on the PC compares the structs, functions and numbers with those of `ash`
(`vulkan/src/renderer/declarations.rs`): a new one needs its row there. It does
not see numbers in the arguments of a call or in locals: give them a constant.
What the platforms do not share (the surface, its function and the extensions)
is in `android.rs` and `metal.rs` of `vulkan/src/renderer/`, with the same names
in both; the tests on the PC compare the two. `metal.rs` is for MoltenVK, which
the app of iOS links. After a change of the crate run `just ios-check`: it
checks the types for iOS, and also finds functions that nothing uses, which the
lint of the PC does not see in this crate. It does not see the tests nor
`renderer/android.rs`.
`canvas/src/gpu.rs` is the pure
half: it decodes the frame's words into one batch of quads, the
instances of one buffer: a shape, a sprite (atlas source rect, rotation
about the destination centre, tint) or a triangle of a polygon (by
ear-clipping) each. A
circle, a line and a rounded rect are the same box with round corners:
`canvas.frag` (in `vulkan/shaders/`) works out how much of a pixel it covers,
so their edges are smooth, as those of the Java painter. Those of a plain rect
and of a polygon are hard, so two that touch show no seam. The quads are
grouped into runs by texture, with the texture cache's bookkeeping
(bounded: 1,024 textures, 24 MiB, least-recently-used eviction that
never names a texture the frame being drawn samples). A shape samples
nothing, so only a sprite of another image cuts a run, and one with no
sprite binds a 1x1 white texture. One pipeline serves all but the large
shapes: on the Adreno 508 a pixel of `canvas.frag` costs 2.5 times one of
a color alone, also where a shape covers it whole, and a branch in the
shader does not change that. So a plain rect or the middle of a box, from
40,000 pixels of the screen on, is a run of its own (`Part` in
`canvas/src/gpu.rs`) with `plain.frag`, and the rim of that box another one.
Both have `large.vert`: with its lines in `canvas.vert` a frame of small shapes
lost 4 %. A change of pipeline costs 30 to 50 us of the GPU, as each tile
repeats it, so smaller parts lose. That GPU lowers its clock when a frame
leaves it time: compare the times of `vkCmdWriteTimestamp` only between
frames that fill it. It takes some 40 ms to make a pipeline, and each new
swapchain, as after a turn, makes them all: a `VkPipelineCache` of the device,
in memory, leaves that to the first of each kind, and serves those of a
`Scene` too. To check the edges, `fixtures/android/edges.agcb` shows one still
frame by each painter in turn. For the cost, `crowd.agcb` logs a line for a
normal frame, for that one behind a menu and behind a card of buttons, and for
a heavy frame, with each painter. A resize recreates the swapchain at the
pixel size; the program still sees dp. On a turned screen the images keep the
sides of the panel and the vertices are drawn turned (`Turn` in
`canvas/src/gpu.rs`), so Android has nothing to turn or stretch. To check it,
use a scene with another shape in each corner, both landscape sides and upside
down: a symmetric one hides a turn. The log has the size and the turn of the
images, and `dumpsys SurfaceFlinger` says `DEVICE` for the surface when the GPU
does not compose it.

A program whose frames take almost a refresh gets a second frame in flight
(`Pace` in `vulkan/src/lib.rs`, and `vulkan/src/renderer/flight.rs`): the next
one is made while the GPU ends the last. It is not for all, as a light frame
would then show 13 ms later, and the choice has to last: made for each frame,
the program goes in steps of 3 and 31 ms at a steady 60 frames a second, which
no count of frames shows. To see it, give each present an id with
`VK_GOOGLE_display_timing`, and compare the times of the program with those of
the screen. The rule takes its time from the clock of the GPU, and is proved on
an Adreno 508 at 60 Hz only. It comes over 0.88 of a refresh of work and goes
under 0.80, so a program between them, of some 13.4 to 14.7 ms at 60 Hz, keeps
the second frame once it has it. On another GPU, look for a change back and
forth: with two frames the clock starts after the color output of the frame
before. At 90 or 120 Hz a program at the limit may stay at one frame, as the
work leaves out the textures, the submit and the present. A program that asks
for `Canvas.present_waits(true)` also gets the second frame, and with it a touch
some 25 ms later.

`AndroidCanvas.vulkan(true)` answers true only once that renderer is
presenting. A frame the backend refuses — a widget tree, an unknown
or truncated word, a polygon that crosses itself, a sprite naming
an image the frame does not hold, one sampling more textures than
the cache holds, texts that do not fit in their image, or any clear whose
alpha is not `0xFF` — is never taken from the surface: it is marked
there (`Surface::refuse`) for the untouched Java painter, that very
frame alone, and the renderer draws the next one. The buffer of the
quads grows, so no number of shapes is refused. A runtime failure (no
Vulkan, no usable format) turns the mode off until the program asks again
or a new run begins, so unsupported devices always run.

Some failures get one more try first, with the last frame shown again
(`vulkan/src/recovery.rs` decides, `recover` does it): a lost surface or a late
frame gets a new surface and swapchain, a lack of memory also frees the images,
texts and meshes, and a lost device gets a new `Renderer`, which takes only the
window from the old one. The second failure in a row turns the mode off: with no
frame since the first, within 10 seconds and 60 frames of it, or within 10
seconds for a device. If Vulkan was on, the next window then tries again, with
no new request; a request that was answered `false` leaves nothing for later. A
failure waits in `Renderer::broken` until the commands were read, so a window
that went away is seldom used; Android then says that the surface is lost or
that the window is in use. What the swapchain had is destroyed after a wait for
the device. To try it, build with `just android PROGRAM aarch64 faults` and set
the property `debug.agentica.fault` (`vulkan/src/renderer/fault.rs` has its
form): `vkQueueSubmit,-4,2;1` is two lost devices in a row. In that build the 10
seconds are 1.

The log has the GPU, its driver and its Vulkan when the renderer starts, and the
reason of each failure with the call and its `VkResult` by name
(`vulkan/src/renderer/fault.rs`): a new call goes through `failed!`.

Polygon work is bounded too: past 2,048 points a polygon is refused,
and the segment-crossing check that catches crossed polygons runs only
up to 512 points — a crossed polygon larger than that may fill
differently here than in Java (an ear clip over a self-crossing
outline).

The view of Java lies over the surface of Vulkan, so a change of
painter is a matter of when that view is clear: `Front` in
`android/src/surface.rs` counts its looks, one a refresh. Java takes a refused
frame one look after the last one of Vulkan. Vulkan then waits until the
metrics of the window (`MainActivity.told`) say that the frame is on the screen,
or for a second, and one look more. The view clears once there is a new frame
under it, and the next one waits until that was seen. To check it, film
`fixtures/android/refused.agcb` with `screenrecord`: each frame has its
number in bars. On the Moto G6 Plus the film has no black, and none shows after a
later one, also when Java takes several refreshes to paint it. Of the last
800 frames, one is not in the film, and four with a build that always has two in
flight. `registerFrameCommitCallback` is too early for
that: it comes before the GPU ends, and so do the metrics before Android 12.

The meshes of `Scene` (`boards/android/scene.agc` has the contract, the format
of a mesh and the axes) travel in the frame beside its words, so the Java
painter never sees them. In `canvas/src/`, `scene.rs` is the host module,
`mesh.rs` checks the bytes, `space.rs` has the matrices, and
`renderer/scene.rs` of `vulkan` draws. The first frame with a mesh makes a second render pass, with a depth
buffer, for the images of the swapchain; it goes away with them, so it follows
their size and turn. In that pass the meshes come first and the shapes of
`Canvas` after them, with no depth test, by the same shaders. A frame with no
mesh takes the pass it always had. The parts of a frame are the instances of one
buffer, sorted by mesh, so each mesh is one draw whatever its parts. A mesh is
uploaded at the first frame that shows it, and freed at a frame after the
program and the frames have dropped it, or when Vulkan goes off or starts again
for a lost device or a lack of memory. One that the program keeps stays while it
draws in 2D, as it may show it again; so does the depth buffer, until the
swapchain goes. `AndroidCanvas.vulkan(false)` frees all the meshes.

`Scene.available` is true also while a hidden app has no window. Back from
there, Java takes the frames until the renderer has its window, so the program
never waits for it. Java drops those with meshes, and the renderer then draws
the last one again (`Surface::show_again`). A window that fails gets one more
try; if that fails too, Vulkan goes off and Java draws that last one. Meanwhile
the Java painter has the last words that it drew, which may be an old 2D screen.
On the Moto G6 Plus a film of three returns does not show it, as the picture
that the system keeps of the app is over it.

To check it: `fixtures/android/scene.agcb` (turn the screen each way, leave and
come back; a touch on the left half sends Vulkan away) and, for the cost,
`scene-steps.agcb`, which logs a line for each step. Moto G6 Plus (Adreno 508):
60 frames a second in all its steps, up to 1,600 parts, 150 meshes in a frame,
or 320,000 triangles. The program takes 8 to 19 us for each part, its own loop
included, so the parts are what fills a frame: 1,600 of them take 12.5 ms. The
validation layers of Khronos report nothing: push the `x86_64` library to
`/data/local/debug/vulkan` of an emulator with `adb root` and `setenforce 0`,
and set `debug.vulkan.layers` to `VK_LAYER_KHRONOS_validation`.

The texts are quads too, in the order of the calls. `Letters.java` writes each
new one, white, with the same `Paint` settings as the Java painter, and
`canvas/src/letters.rs` keeps it by its bytes and size in one image of
2048 by 1024, which the quads sample with the color as the tint. One with an
emoji, which has colors of its own, is written again for each color. Each digit
is apart, so a
counter needs nothing new; a text with letters past U+02FF is one part, as they
may join or go from right to left. A frame copies only its new texts, in its own
commands. When there is no room the image starts again with the texts of that
frame, and one whose own do not fit is refused. A text starts on a whole pixel,
so one that moves slowly goes a pixel at a time. The view of Java over the
surface draws nothing meanwhile: on the Moto G6 Plus one text that changed there
in each frame cost 4 ms of `RenderThread` and 1.6 of the UI thread.

With no Vulkan (or the intent extra off) `AndroidCanvas.vulkan(true)` answers
false and the next case is the untouched Canvas demo. After a relaunch the
backend needs the fresh `Gpu` surface of the new activity: until it arrives, the
Canvas demo is what runs. A frame for which the GPU gives no image in a second is
tried again, unless a newer one waits. The shapes program below is the
geometry-and-sprite evidence; the arcade fixture never calls `vulkan(true)`, so
it is no evidence for this backend either way. The spike's circles QA follows.
Recorded manual QA:

- Moto G6 Plus (Snapdragon 660, Adreno 508, AdrenoVK, Vulkan
  1.1): "Balls (Vulkan)" presents (`vulkan: presenting Canvas
  (FIFO)` in `adb logcat -s agentica` now; then "presenting
  balls"); taps add balls to the
  cap of 80 — 27 taps sent, cap reached at 24 (8 at start, +3 a
  tap), the rest no-ops, still at the cap. The header bar
  (title, ball count, moving fps) was observed on the Moto and
  gone in the menu (screenshots in #178 QA); rotate and
  HOME/resume re-presented without freeze, though a hitch
  beyond a frame and highlight blending were not recorded.
  Over ~2 s windows each, SurfaceFlinger counts 126 frames at
  59.86 fps; the Canvas case at the same load counts 120
  frames at 59.85 fps by DisplayPresentTime: different
  counters, both at the display limit, so no speedup is
  claimed. Back returns to the menu, and a forced fallback
  (`--ez vulkan false`) runs the Canvas demo with no GPU
  surface.
- Emulator `agentica35` (API 35, x86_64, SwiftShader Vulkan
  1.3 on ranchu): presents FIFO, same pid (1708) before/after
  a tap and Back, `Destroyed VkDevice`/`Destroyed
  VkInstance` log lines on Back, and a forced-fallback launch
  works. The first attempt hit emulator ColorBuffer/input
  instability; a rerun with 4 GiB was clean.
- Moto G6 Plus (Snapdragon 660, Adreno 508), shapes program,
  after `ff0dd22` (the texture-view swizzle fix): tap enables
  Vulkan (`qa enable vulkan=true`, `vulkan: presenting Canvas
  (FIFO)`, same pid). Pixel counts match the Canvas shot of the
  same scene exactly: red rect (243,20,62), green rounded rect
  (74,222,128), circles (56,189,248) and (232,121,249), line
  (250,204,21), polygon (251,146,60), background (16,16,24). The
  sprite atlas matches too — the rotated tile, the tinted tile
  and the whole-sprite tile grid, pixel for pixel.
- Emulator `agentica35` (API 35, x86_64, SwiftShader Vulkan
  1.3), same shapes program: the same pixel-exact result against
  the Canvas shot, all 12 atlas tiles included.
- Mali: not yet run. Deferred as the remaining QA: the owner has a
  Poco X6 Pro (Mali-G615 MC6) to try another moment. Not claimed
  until run.

Integration record (card #1950, docs slice): the paper side is
checked — Canvas protocol, UI tree, the host registry and the
Android build recipe, and the GPU surface all build into one APK
(`just android-check`, `just android fixtures/android/arcade.agcb`
and `fixtures/android/hub.agcb`). Of the manual list above, only
the Vulkan items are recorded in this file (the Moto G6 Plus and
emulator runs above, lane by lane). The rest — the storybook and
widget pages, fields and values, the hub and arcade programs,
back/keyboard/rotation, the app hidden and opened again, and a
program that fails on screen — has no run recorded here yet. The
coordinator's final pass on the Moto, over this whole list in one
integrated build, is still pending; do not read the paper check
above as that pass.

`AndroidCanvas.keyboard` is a request that the UI thread picks up once a frame. A
keyboard edits the text it has sent, so `Typed.java` (plain Java) keeps that
text and turns each edit into Backspaces and new Text; `Keyboard.java` connects
it to Android. `just android-java-check` runs `TypedCheck` over it: a new kind
of edit gets a row there. `MainActivity.fit` takes the keyboard off
`Canvas.height()` by the window's visible frame, as a full screen window is not
resized for it on every version. Known limit: a keyboard cannot move the cursor or select, so its arrows
and its swipe over the space bar do nothing. Try both on the phone with
`fixtures/android/typing.agcb`.

## Local QEMU emulation

`just qemu` builds `crates/adapters/qemu/` (`thumbv6m-none-eabi`) and runs it
under `qemu-system-arm -cpu cortex-m3 -machine mps2-an385` with semihosting
(local only). `mps2-an385` provides 4 MiB Flash and 4 MiB SRAM,
which fits the VM, embedded `.agcb` fixtures, and the static heap region.

Measures printed by `just qemu`:
- binary size (ELF bytes and `size` sections: `.text`, `.data`, `.bss`)
- `heap_left_after_load` (bytes remaining after `Vm::load` per sample)
- `emulated_steps_per_sec` (steps/s under QEMU emulation, clearly emulated)

A program run by `just qemu-run` gets the `Serial` and `Gpio` modules of
`micro-board` (declared in `boards/qemu/`): `src/wiring.rs` maps them to the
CMSDK UARTs and the FPGA user LEDs (QEMU leaves the CMSDK GPIO blocks
unimplemented), and `micro_board::drive` replaces `run_to_end`. The third
argument of `qemu-run` is a file for UART 0. A new board implements
`micro_board::Wiring`; the module logic and its tests stay in `micro-board`.

`MICRO_QEMU_HEAP_BYTES` overrides the static heap region size at compile time
(default `524288`) to test heap-limit boundaries.

`just qemu-check` and `just esp32s3-qemu-check` are Agentica tests in
`checks/`, run by the pinned Agentica release (`agentica test`; `AGENTICA`
names its binary). Each row runs `just qemu-run` (or `esp32s3-qemu-run`)
through `Process` and compares the exit code, stdout and stderr with
`NAME.expected`, `NAME.stderr` and `NAME.exit` next to the program (the last
two only when not empty and 0), or with the JSON golden of
`fixtures/conformance/`. A new program with a `NAME.expected` needs a row:
a test fails when the files and the rows differ. CI's `qemu` job runs `just
qemu-check` with `qemu-system-arm` from apt and the release named in
`crates/core/format/src/version.rs` (checked against its `SHA256SUMS`);
`just esp32s3-qemu-check` stays local only.

## A physical board

Do this when a board is real hardware, above all one that is borrowed: what is
on its flash is not ours.

1. **Back up first.** `esptool read-flash 0 ALL dump.bin` (the whole chip;
   never a hard-coded size, the board may be 4 MB, not 16 MiB). Keep the dump.
2. **Pre-flight, read-only.** Parse the dumped partition table and stop on any
   difference from what the PR expects. Check the restore slice with
   `esptool --chip esp32s3 image-info SLICE` and the chip with
   `esptool get-security-info`. Nothing is written until all three pass.
3. **Never a runner or tool that writes the bootloader or the partition
   table.** No `espflash flash` as the cargo runner, no merged image: they
   rewrite `0x0` and `0x8000` and delete the owner's data partitions. Write
   only the app slice.
4. **Verify the restore.** Write the backup slice back, read it again and
   compare the bytes, before you call the board returned.
5. **Flush stdout before every wait or sleep** on a buffered console such as
   USB-Serial-JTAG: it sends only when its 64-byte FIFO fills, so output comes
   in bursts. QEMU's UART does not show this, so a QEMU run cannot prove it.
