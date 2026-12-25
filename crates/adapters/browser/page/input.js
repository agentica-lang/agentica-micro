// What the user does, as the events of `Canvas`: `src/page.rs` has the calls.

// In the order of `touch`.
const TOUCHES = ["pointerdown", "pointermove", "pointerup", "pointercancel"];
// In the order of `key`.
const KEYS = ["Escape", "Backspace", "Enter"];

export function listen(view, micro, put, goOn, over) {
  for (const [kind, name] of TOUCHES.entries()) {
    view.addEventListener(name, (event) => {
      if (name === "pointerdown") {
        if (event.button !== 0) return;
        // Its moves and its end come here from out of the canvas too.
        view.setPointerCapture(event.pointerId);
      }
      if (micro.touch(kind, event.pointerId, event.clientX, event.clientY)) goOn();
    });
  }
  view.addEventListener("contextmenu", (event) => event.preventDefault());

  function type(text) {
    put(new TextEncoder().encode(text));
    micro.typed();
  }

  addEventListener("keydown", (event) => {
    const { key } = event;
    const command = (event.ctrlKey || event.altKey) && !event.getModifierState("AltGraph");
    if (over() || command || event.metaKey || event.isComposing) return;
    if (KEYS.includes(key)) micro.key(KEYS.indexOf(key));
    // The others have a name: "Tab", "ArrowUp".
    else if ([...key].length === 1) type(key);
    else return;
    event.preventDefault();
    goOn();
  });
  addEventListener("paste", (event) => {
    if (over()) return;
    type(event.clipboardData.getData("text"));
    goOn();
  });
}
