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
  if (lane.op === "any") return "spare finger";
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

/** One plain line about a step. */
export function explainStep(run, index) {
  const step = run.steps[index];
  const last = index === run.steps.length - 1;
  if (last && run.truncated) return "The drawing stops here. The search itself went on.";
  if (last) return outcome(run, step);
  return reading(run, step);
}

function outcome(run, step) {
  if (!run.result) {
    return step.symbol
      ? `${sayLetter(step.symbol.text)} fits nothing, and no fingers are left: no match.`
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

function reading(run, { symbol, threads, matched }) {
  const letter = symbol ? capital(sayLetter(symbol.text)) : "The end of the text";
  if (!threads.length) return `${letter} can’t start a match, so on to the next one.`;
  const names = (wanted) => [...new Set(threads.filter(wanted).map((thread) => laneName(run.lanes[thread.lane])))];
  const fits = names(({ fate }) => fate === "on");
  const fails = names(({ fate }) => fate === "refused").filter((name) => !fits.includes(name));
  const goesOn = `${letter} fits ${list(fits, "and")}, so ${fits.length === 1 ? "that finger goes" : "those fingers go"} on.`;
  if (matched !== null) return `That’s a match, but a longer or better one may come. ${fits.length ? goesOn : ""}`.trim();
  if (!fits.length) return `${letter} isn’t ${list(fails, "or")}, so ${fails.length === 1 ? "that finger lifts" : "those fingers lift"} off.`;
  if (!fails.length) return goesOn;
  return `${goesOn} It isn’t ${list(fails, "or")}.`;
}

const capital = (text) => (text.startsWith("a ") ? `A${text.slice(1)}` : text);

/** “a, b and c”, or the first few and a count. */
function list(names, word) {
  const shown = names.length > 4 ? [...names.slice(0, 3), `${names.length - 3} more`] : names;
  return shown.length < 2 ? shown.join("") : `${shown.slice(0, -1).join(", ")} ${word} ${shown.at(-1)}`;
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
