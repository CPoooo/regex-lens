// Ties the page together: what was typed, the run it gives, and the step shown.

import { readAddress, saveAddress } from "./address.js";
import { engineModule } from "./assets.js";
import { drawBoxes } from "./boxes.js";
import { Chart } from "./chart.js";
import { RED } from "./colours.js";
import { load } from "./engine.js";
import { EXAMPLES } from "./examples.js";
import { markPattern } from "./field.js";
import { setUpRace } from "./race.js";
import { heldGroups, readRun } from "./run.js";
import { mark } from "./threads.js";
import { between, explainStep, groupName } from "./words.js";

const $ = (id) => document.getElementById(id);
const MOST_STEPS = 400;
/** Threads times steps that the page will draw. Big patterns get fewer steps. */
const MOST_CELLS = 80_000;
const PACE = matchMedia("(prefers-reduced-motion: reduce)").matches ? 1200 : 420;
const PLAY = "M5 3l16 9L5 21z";
const PAUSE = "M5 4h5v16H5zM14 4h5v16h-5z";

const flagButtons = [...document.querySelectorAll("[data-flag]")];
const phone = matchMedia("(max-width: 700px)");

let engine;
let run = null;
let step = 0;
/** Every match in the text as [start, end], and which one is on the chart. */
let matches = [];
let shown = 0;
let playing = 0;
/** The pattern has a mistake, so the chart is an older one. */
let stale = false;

const chart = new Chart($("chart"), (picked) => {
  pause();
  goTo(picked);
});

const typed = () => ({
  pattern: $("pattern").value,
  text: $("text").value,
  flags: flagButtons.filter((b) => b.getAttribute("aria-pressed") === "true").map((b) => b.dataset.flag).join(""),
});

function fillIn({ pattern, text, flags = "" }) {
  $("pattern").value = pattern;
  $("text").value = text;
  for (const button of flagButtons) button.setAttribute("aria-pressed", flags.includes(button.dataset.flag));
}

/** Searches again after a change. `at` is the step to open on; the last if left out. */
function search({ which = 0, at = Infinity } = {}) {
  pause();
  fitText();
  const { pattern, text, flags } = typed();
  const explained = explainMatch(pattern, flags, text, which);
  const { error } = explained;
  $("error").hidden = !error;
  stale = Boolean(error);
  document.body.classList.toggle("stale", stale);
  $("play").disabled = stale;
  if (error) {
    $("back").disabled = $("on").disabled = true;
    if (!run) $("explanation").textContent = "The chart appears once the pattern is mended.";
    $("error").textContent = `${capital(error.message)}.`;
    markPattern($("marks"), $("pattern"), [{ start: error.start, end: error.end, kind: "wrong" }]);
    return;
  }
  run = readRun(explained);
  matches = explained.matches.map(([start, end]) => [start, end]);
  shown = which;
  step = Math.min(at, run.steps.length - 1);
  chart.show(run, step, matches.slice(0, shown));
  drawFrame();
  drawStep();
  saveAddress({ pattern, text, flags });
}

/** Explains the search that finds match number `which`. */
function explainMatch(pattern, flags, text, which) {
  const first = engine.explain(pattern, flags, text, 0, 1);
  if (first.error) return first;
  const limit = Math.max(20, Math.min(MOST_STEPS, Math.floor(MOST_CELLS / first.states.length)));
  if (which === 0) return engine.explain(pattern, flags, text, 0, limit);
  const [, end] = first.matches[which - 1];
  const explained = engine.explain(pattern, flags, text, end, limit);
  // After a match, an empty one at the same place doesn't count: the search
  // goes on from the next letter.
  if (String(explained.nfa.result) === String(first.matches[which]) || explained.nfa.truncated) return explained;
  const letter = first.symbols.find((symbol) => symbol.at === end);
  return engine.explain(pattern, flags, text, end + letter.len, limit);
}

const capital = (text) => text[0].toUpperCase() + text.slice(1);

/** The parts that stay the same from step to step. */
function drawFrame() {
  const total = matches.length >= 1000 ? "1000 or more" : matches.length;
  $("which").textContent = matches.length ? `Match ${shown + 1} of ${total}` : "No match";
  $("next-match").hidden = matches.length < 2;
  document.body.classList.toggle("many", matches.length > 1);
  $("cut").hidden = !run.truncated;
  $("cut").textContent = `The chart stops after ${run.steps.length} letters. All matches were still found, the fast way.`;
}

function drawStep() {
  const badges = chart.badges();
  $("explanation").textContent = explainStep(run, step);
  drawCaptures();
  drawLegend();
  drawBoxes($("boxes"), run, step, phone.matches);
  markPattern($("marks"), $("pattern"), litSpans(badges));
  $("back").disabled = step === 0;
  $("on").disabled = step === run.steps.length - 1;
}

/** The pieces of pattern being read, most preferred first. */
function litSpans(badges) {
  return [...badges]
    .filter(([lane]) => lane > 0)
    .map(([lane, { first, colour }]) => {
      const [start, end] = run.lanes[lane].span;
      const kind = `${first ? "first" : "also"} ${colour === RED ? "red" : "other"}`;
      return { start, end, kind };
    });
}

function drawCaptures() {
  const held = heldGroups(run, run.steps[step]);
  $("captures").replaceChildren(
    ...held.map((group) => {
      const piece = document.createElement("span");
      piece.textContent = `${groupName(group)}: “${between(run, group.start, group.end)}”${group.open ? " so far" : ""}`;
      return piece;
    }),
  );
}

function drawLegend() {
  const past = run.steps.slice(0, step + 1);
  const made = past.filter(({ move }) => move);
  const built = made.filter(({ move }) => move.built).length;
  const entry = (kind, text) => {
    const item = document.createElement("span");
    item.append(mark(kind), text);
    return item;
  };
  const dropped = past.some(({ threads }) => threads.some(({ fate }) => fate === "dropped"));
  $("legend").replaceChildren(
    entry("built", `move worked out: ${built}`),
    entry("table", `already in the table: ${made.length - built}`),
    entry("refused", "refused"),
    ...(run.hasChecks ? [entry("check", "check passed")] : []),
    ...(dropped ? [entry("dropped", "dropped for a better match")] : []),
    entry("match", "a match ends"),
    entry("first", "wins if several match"),
  );
}

function goTo(next) {
  if (stale) return;
  const clamped = Math.max(0, Math.min(run.steps.length - 1, next));
  if (clamped === step) return;
  step = clamped;
  chart.go(step);
  drawStep();
}

function play() {
  if (stale) return;
  if (step === run.steps.length - 1) goTo(0);
  // Read out only where it stops, not every letter on the way.
  $("explanation").setAttribute("aria-live", "off");
  playing = setInterval(() => {
    goTo(step + 1);
    if (step === run.steps.length - 1) pause();
  }, PACE);
  showPlaying(true);
}

function pause() {
  if (!playing) return;
  clearInterval(playing);
  playing = 0;
  $("explanation").setAttribute("aria-live", "polite");
  showPlaying(false);
}

function showPlaying(on) {
  $("play-word").textContent = on ? "Pause" : "Play";
  $("play-shape").setAttribute("d", on ? PAUSE : PLAY);
}

const toggle = () => (playing ? pause() : play());

function stepBy(count) {
  pause();
  goTo(step + count);
}

/** Lets the text field grow to three lines. */
function fitText() {
  const lines = Math.min(3, $("text").value.split("\n").length);
  $("text").rows = lines;
}

function onKey(event) {
  if (event.ctrlKey || event.metaKey || event.altKey) return;
  if (event.target.matches("input, textarea")) return;
  const act = {
    ArrowLeft: () => stepBy(-1),
    ArrowRight: () => stepBy(1),
    Home: () => stepBy(-Infinity),
    End: () => stepBy(Infinity),
    " ": toggle,
  }[event.key];
  if (!act || (event.key === " " && event.target.matches("button"))) return;
  event.preventDefault();
  act();
}

function setUpExamples() {
  for (const example of EXAMPLES) {
    const button = document.createElement("button");
    button.type = "button";
    button.textContent = example.name;
    button.addEventListener("click", () => openExample(example, button));
    $("examples").append(button);
  }
}

function openExample(example, button) {
  fillIn(example);
  chooseExample(button);
  $("lesson").textContent = example.lesson;
  search({ at: example.step });
}

function chooseExample(chosen) {
  for (const button of $("examples").children) button.setAttribute("aria-pressed", button === chosen);
}

function edited() {
  chooseExample(null);
  search();
  // Inside a frame nobody sees the address, and a broken pattern isn't saved.
  const share = window.top === window && !stale ? " The address of this page now holds it, so you can share it." : "";
  $("lesson").textContent = `Your own pattern.${share}`;
}

function listen() {
  $("pattern").addEventListener("input", edited);
  $("text").addEventListener("input", edited);
  $("pattern").addEventListener("scroll", () => ($("marks").scrollLeft = $("pattern").scrollLeft));
  for (const button of flagButtons) {
    button.addEventListener("click", () => {
      const on = button.getAttribute("aria-pressed") !== "true";
      button.setAttribute("aria-pressed", on);
      edited();
      if (on) $("lesson").textContent = `${button.dataset.flag}: ${button.title}.`;
    });
  }
  $("back").addEventListener("click", () => stepBy(-1));
  $("on").addEventListener("click", () => stepBy(1));
  $("play").addEventListener("click", toggle);
  $("next-match").addEventListener("click", () => search({ which: (shown + 1) % matches.length }));
  document.addEventListener("keydown", onKey);
  phone.addEventListener("change", () => stale || drawStep());
  addEventListener("hashchange", openAddress);
}

/** Opens the pattern in the address, if there is one. */
function openAddress() {
  const saved = readAddress();
  if (!saved) return false;
  fillIn(saved);
  edited();
  return true;
}

async function start() {
  setUpExamples();
  try {
    engine = await load(engineModule());
  } catch {
    $("explanation").textContent = "The engine didn’t load. This page needs WebAssembly.";
    return;
  }
  listen();
  if (!openAddress()) openExample(EXAMPLES[0], $("examples").firstChild);
  setUpRace({ form: $("race"), plot: $("race-plot"), result: $("race-result") });
  document.body.classList.add("ready");
}

start();
