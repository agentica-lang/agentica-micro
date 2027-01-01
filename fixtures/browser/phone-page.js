// What the page asks of the browser goes to the output, which has no text yet,
// and the user has other languages each time.
const say = (...what) => document.querySelector("#output").append(`${what.join(" ")}\n`);
const has = (on, name, value) => Object.defineProperty(on, name, { value });
globalThis.open = (url, ...how) => say("open", new URL(url, document.baseURI).href, ...how);
has(navigator, "share", async ({ text }) => say("share", text));
has(navigator, "vibrate", (ms) => say("vibrate", ms));
has(navigator, "clipboard", { writeText: async (text) => say("copy", text) });
const tags = ["pt-br", "tr", "zh-TW", "zh-Hans-CN", "ar-EG-u-nu-latn", "no tag"];
Object.defineProperty(navigator, "languages", { get: () => [tags.shift()] });
