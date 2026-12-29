// Every sentence the page says about a run.

const NAMES = {
  "\\w": "letter, digit or _",
  "\\W": "not a letter or digit",
  "\\d": "digit",
  "\\D": "not a digit",
  "\\s": "space",
  "\\S": "not a space",
  ".": "almost anything",
  "@": "at sign",
  "\\.": "dot",
  " ": "space",
  "\\b": "check: word edge",
  "\\B": "check: no word edge",
  "^": "check: start",
  $: "check: end",
  "\\A": "check: start",
  "\\z": "check: end",
};

/** A few plain words for a lane, or nothing when the pattern says it already. */
export function laneWords(lane) {
  if (lane.op === "any") return "start later";
  if (lane.op === "match") return "a match ends";
  if (lane.label.startsWith("[^")) return "none of these";
  if (lane.label.startsWith("[")) return "one of these";
  return NAMES[lane.label] ?? "";
}

const STAND_INS = { " ": "␣", "\n": "↵", "\t": "⇥" };

/** The label of a lane, safe to draw on its own. */
export function laneName({ label }) {
  if ([...label].length === 1) return glyph(label);
  return label.replace(/[ \n\t]/g, (space) => STAND_INS[space]);
}

/** A letter as it can be written in a sentence. */
function sayLetter(text) {
  if (text === null) return "a broken byte";
  if (text === " ") return "a space";
  if (text === "\n") return "a line end";
  if (text === "\t") return "a tab";
  return `“${glyph(text)}”`;
}

/** Something visible for any character: a stand-in or its number if it has no shape. */
export function glyph(text) {
  if (text === null) return "?";
  if (Object.hasOwn(STAND_INS, text)) return STAND_INS[text];
  if (/^\p{M}/u.test(text)) return `◌${text}`;
  if (/^[\p{C}\p{Z}]/u.test(text)) return text.codePointAt(0).toString(16).toUpperCase().padStart(2, "0");
  return text;
}

const places = (n) => (n === 1 ? "1 place" : `${n} places`);

/** One plain line about a step. */
export function explainStep(run, index) {
  const step = run.steps[index];
  const last = index === run.steps.length - 1;
  if (last && run.truncated) return "The chart stops here. The search itself went on.";
  if (last) return outcome(run, step);
  return `${reading(step)} ${boxWords(step)}`;
}

function outcome(run, step) {
  if (!run.result) {
    return step.symbol
      ? `${sayLetter(step.symbol.text)} leaves nowhere to go: no match.`
      : "The text is over and nothing matched.";
  }
  const [start, end] = run.result;
  if (start === end) return `Match found: an empty one, ${spot(run, start)}.`;
  return `Match found: “${between(run, start, end)}”.`;
}

function spot(run, at) {
  const column = run.symbols.findIndex((symbol) => symbol.at === at);
  return column < 0 ? "at the end of the text" : `just before ${sayLetter(run.symbols[column].text)}`;
}

function reading({ symbol, threads, matched }) {
  const letter = symbol ? sayLetter(symbol.text) : "the end";
  if (!threads.length) return `Reading ${letter}: no place in the pattern can start here.`;
  const takers = threads.filter((thread) => thread.fate === "on").length;
  if (matched !== null) {
    return `A match ends before ${letter}, but ${takers === 1 ? "a better place" : "better places"} can still go on.`;
  }
  if (threads.length === 1) return `Reading ${letter}: the 1 place being read ${takers ? "accepts" : "refuses"} it.`;
  return `Reading ${letter}: ${takers || "none"} of ${places(threads.length)} in the pattern accept${takers === 1 ? "s" : ""} it.`;
}

function boxWords({ move }) {
  if (!move) return "";
  return move.built
    ? `Box ${move.from} had to work its move out.`
    : `Box ${move.from} already knew where to go.`;
}

/** The text between two byte offsets, cut after 40 letters. */
export function between(run, start, end) {
  const letters = run.symbols.filter((symbol) => symbol.at >= start && symbol.at < end);
  const shown = letters.slice(0, 40).map((symbol) => symbol.text ?? "?").join("");
  return shown.replace(/[\n\t]/g, (space) => STAND_INS[space]) + (letters.length > 40 ? "…" : "");
}

export function groupName({ group, name }) {
  return name ?? `group ${group}`;
}

/** What was to the left when a box was entered, if two boxes differ only in that. */
export const BEFORE = {
  edge: "at the start",
  newline: "after a line end",
  word: "after a letter",
  other: "after a non-letter",
  broken: "after a bad byte",
};

/** Milliseconds, with no more digits than were measured. */
export function duration(ms) {
  if (ms >= 1000) return `${(ms / 1000).toFixed(1)} s`;
  if (ms >= 10) return `${Math.round(ms)} ms`;
  if (ms >= 1) return `${ms.toFixed(1)} ms`;
  return ms >= 0.01 ? `${ms.toFixed(2)} ms` : "under 0.01 ms";
}
