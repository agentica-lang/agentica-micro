// What a page can do of `Phone`. What it has not, or the browser refuses, as
// with no touch or key just before, is quietly not done.

// Android has no app for these, and here some would run in the site.
const NOT_LINKS = new Set(["about", "blob", "data", "file", "filesystem", "javascript"]);

export function openUrl(url) {
  const scheme = /^([a-z][a-z0-9+.-]*):/.exec(url)?.[1];
  if (!scheme || NOT_LINKS.has(scheme)) return;
  try {
    // A text such as `https:a` would be of this site.
    open(new URL(url).href, "_blank", "noopener");
  } catch {
    // It is no URL.
  }
}

export function shareText(text) {
  navigator.share?.({ text }).catch(() => {});
}

export function clipboardSet(text) {
  navigator.clipboard?.writeText(text).catch(() => {});
}

export function vibrate(ms) {
  // 0 would end the last one.
  if (ms > 0) navigator.vibrate?.(ms);
}

// The first language of the browser as Android writes it. Android always gives
// the script of Chinese, and a browser only the region.
export function language() {
  try {
    const first = new Intl.Locale(navigator.languages[0]);
    if (first.language !== "zh") return first.toString();
    return new Intl.Locale(first, { script: first.maximize().script }).toString();
  } catch {
    return "und";
  }
}
