/** Reads the pattern, text and flags out of the address, or null if there are none. */
export function readAddress() {
  const saved = new URLSearchParams(location.hash.slice(1));
  if (!saved.has("p")) return null;
  return {
    pattern: saved.get("p").slice(0, 2000),
    text: (saved.get("t") ?? "").slice(0, 2000),
    view: saved.get("v") === "watch" ? "watch" : "explain",
    flags: [..."imsU"].filter((flag) => saved.get("f")?.includes(flag)).join(""),
  };
}

let waiting;

/** Saves them there, once typing pauses: browsers limit how often this may happen. */
export function saveAddress({ pattern, text, flags, view }) {
  clearTimeout(waiting);
  waiting = setTimeout(() => {
    const saved = new URLSearchParams({ p: pattern, t: text });
    if (flags) saved.set("f", flags);
    if (view === "watch") saved.set("v", view);
    try {
      history.replaceState(null, "", `#${saved}`);
    } catch {
      // A sandboxed page has no address of its own to change.
    }
  }, 250);
}
