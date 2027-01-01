// What the user does, as the events of `Canvas`: `src/page.rs` has the calls.

// In the order of `touch`.
const TOUCHES = ["pointerdown", "pointermove", "pointerup", "pointercancel"];
// In the order of `key`.
const KEYS = ["Escape", "Backspace", "Enter"];
// One character, as the other keys have a name: "Tab", "ArrowUp". A key of
// another script may type two.
const TYPES = /^.$|[^\0-\x7f]/su;
// `Events` takes 64 KiB of one text, and says that it cut a longer one.
const MAX_PASTE = 64 * 1024 + 1;

// The first button of a mouse, or what touches the screen: a pen over it may
// have its button down too.
function touching({ pointerType, buttons, pressure }) {
  if (pointerType === "mouse") return (buttons & 1) === 1;
  return pointerType === "touch" || pressure > 0;
}

// Whether a move tells that `touching` may be another one, as it does while
// another button is down.
function changes({ pointerType, button }) {
  return pointerType === "mouse" ? button === 0 : button !== -1;
}

// Option types characters on a Mac.
function command(event) {
  if (event.metaKey) return true;
  if (event.getModifierState("AltGraph")) return false;
  return event.ctrlKey || (event.altKey && !/Mac|iP/.test(navigator.platform));
}

export function listenTouches(view, micro, goOn, deaf) {
  for (const [kind, name] of TOUCHES.entries()) {
    view.addEventListener(name, (event) => {
      if (deaf()) return;
      let touch = kind;
      if (name === "pointermove" && changes(event)) {
        touch = TOUCHES.indexOf(touching(event) ? "pointerdown" : "pointerup");
      }
      if (TOUCHES[touch] === "pointerdown") {
        if (!touching(event)) return;
        // Its moves and its end come here from out of the canvas too.
        view.setPointerCapture(event.pointerId);
      }
      if (micro.touch(touch, event.pointerId, event.clientX, event.clientY)) goOn();
    });
  }
  view.addEventListener("contextmenu", (event) => event.preventDefault());
  // Firefox pastes the selection with the middle button.
  view.addEventListener("auxclick", (event) => event.preventDefault());
}

export function listenKeys(micro, put, goOn, deaf) {
  function type(text) {
    put(new TextEncoder().encode(text.slice(0, MAX_PASTE)));
    micro.typed();
  }

  addEventListener("keydown", (event) => {
    const { key } = event;
    const typed = TYPES.test(key);
    if (deaf() || command(event) || event.isComposing) return;
    if (!typed && !KEYS.includes(key)) return;
    event.preventDefault();
    if (typed) type(key);
    // One press is one Back, however long it is.
    else if (key !== "Escape" || !event.repeat) micro.key(KEYS.indexOf(key));
    goOn();
  });
  addEventListener("paste", (event) => {
    if (deaf()) return;
    type(event.clipboardData.getData("text"));
    goOn();
  });
}
