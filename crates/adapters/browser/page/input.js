// What the user does, as the events of `Canvas`: `src/page.rs` has the calls.

// In the order of `touch`.
const TOUCHES = ["pointerdown", "pointermove", "pointerup", "pointercancel"];
// In the order of `key`.
const KEYS = ["Escape", "Backspace", "Enter"];
// One character, as the other keys have a name: "Tab", "ArrowUp". A key of
// another script may type two.
const TYPES = /^.$|[^\0-\x7f]/su;
// `Events` takes so many bytes of one text.
const MAX_PASTE = 64 * 1024;

// Option types characters on a Mac.
function command(event) {
  if (event.metaKey) return true;
  if (event.getModifierState("AltGraph")) return false;
  return event.ctrlKey || (event.altKey && !/Mac|iP/.test(navigator.platform));
}

export function listen(view, micro, put, goOn, over) {
  for (const [kind, name] of TOUCHES.entries()) {
    view.addEventListener(name, (event) => {
      let touch = kind;
      // While another button is down, the first one is told in a move.
      if (name === "pointermove" && event.button === 0) {
        touch = TOUCHES.indexOf(event.buttons & 1 ? "pointerdown" : "pointerup");
      }
      if (TOUCHES[touch] === "pointerdown") {
        if (event.button !== 0) return;
        // Its moves and its end come here from out of the canvas too.
        view.setPointerCapture(event.pointerId);
      }
      if (micro.touch(touch, event.pointerId, event.clientX, event.clientY)) goOn();
    });
  }
  view.addEventListener("contextmenu", (event) => event.preventDefault());

  function type(text) {
    put(new TextEncoder().encode(text.slice(0, MAX_PASTE)));
    micro.typed();
  }

  addEventListener("keydown", (event) => {
    const { key } = event;
    const typed = TYPES.test(key);
    if (over() || command(event) || event.isComposing) return;
    if (!typed && !KEYS.includes(key)) return;
    event.preventDefault();
    if (typed) type(key);
    // One press is one Back, however long it is.
    else if (key !== "Escape" || !event.repeat) micro.key(KEYS.indexOf(key));
    goOn();
  });
  addEventListener("paste", (event) => {
    if (over()) return;
    type(event.clipboardData.getData("text"));
    goOn();
  });
}
