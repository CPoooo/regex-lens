// Times the browser's RegExp and regex-lens on the same texts, here and now.

import { raceWorker } from "./assets.js";
import { BLUE, GRID, RED } from "./colours.js";
import { el, svg, words } from "./svg.js";
import { duration } from "./words.js";

const PATIENCE = 5000;
const LENGTHS = [10, 12, 14, 16, 18, 20, 22, 24, 26, 28, 30, 32, 34, 36, 38, 40];
const MILLION = 1_000_000;

/** Time of one run, from as many runs as it takes to get past a coarse clock. */
function clock(run) {
  for (let runs = 1; ; runs *= 4) {
    const start = performance.now();
    for (let i = 0; i < runs; i++) run();
    const spent = performance.now() - start;
    if (spent >= 25) return spent / runs;
  }
}

const breathe = () => new Promise((resolve) => setTimeout(resolve));

/** Asks the worker for one time. Resolves to `{ ms }`, `{ error }`, `{ stopped }` or `{ blocked }`. */
function ask(worker, question) {
  return new Promise((resolve) => {
    const timer = setTimeout(() => resolve({ stopped: true }), PATIENCE);
    const finish = (answer) => {
      clearTimeout(timer);
      resolve(answer);
    };
    worker.onmessage = ({ data }) => finish(data);
    worker.onerror = () => finish({ blocked: true });
    worker.postMessage(question);
  });
}

function startWorker() {
  try {
    return raceWorker();
  } catch {
    return null;
  }
}

/** The growing texts, one per length: the repeated piece, then the ending. */
const textOf = ({ repeat, ending }, length) => repeat.repeat(Math.ceil(length / [...repeat].length)) + ending;

/**
 * Runs the whole race. Calls `show` with the results so far after each time.
 * @returns the results: `{ browser: [{ length, ms }], lens: [...], million, stoppedAt, blocked, error }`
 */
async function runRace(engine, entry, show) {
  const results = { ...entry, browser: [], lens: [], million: null, stoppedAt: null, blocked: false, error: null };
  const problem = engine.search(entry.pattern, "", "").error;
  if (problem) return { ...results, error: `regex-lens: ${problem.message}.` };
  const worker = startWorker();
  results.blocked = !worker;
  try {
    for (const length of LENGTHS) {
      const text = textOf(entry, length);
      results.lens.push({ length, ms: clock(() => engine.search(entry.pattern, "", text)) });
      show(results);
      await breathe();
      if (results.blocked) continue;
      const answer = await ask(worker, { pattern: entry.pattern, text });
      if (answer.error) return { ...results, error: `This browser’s RegExp: ${answer.error}.` };
      if (answer.blocked) results.blocked = true;
      else if (answer.stopped) results.stoppedAt = length;
      else results.browser.push({ length, ms: answer.ms });
      show(results);
      if (answer.stopped) break;
    }
  } finally {
    worker?.terminate();
  }
  const long = textOf(entry, MILLION - [...entry.ending].length);
  await breathe();
  results.million = clock(() => engine.search(entry.pattern, "", long));
  return results;
}

const EMPTY = { browser: [], lens: [], stoppedAt: null };

/** Wires up the form and draws its empty plot. Nothing is timed until it is sent. */
export function setUpRace({ form, plot, result }, engine) {
  const button = form.querySelector("button");
  const draw = (results) => plot.replaceChildren(drawPlot(results, plot.clientWidth));
  let latest = EMPTY;
  draw(latest);
  say(result, ["Nothing has been measured yet."]);
  new ResizeObserver(() => draw(latest)).observe(plot);

  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    const { pattern, repeat, ending } = Object.fromEntries(new FormData(form));
    if (!repeat) return say(result, ["Repeat needs at least one letter."]);
    button.disabled = true;
    say(result, ["Running. This takes up to 20 seconds."]);
    try {
      latest = await runRace(engine, { pattern, repeat, ending }, (results) => {
        latest = results;
        draw(results);
      });
      draw(latest);
      say(result, sentences(latest));
    } finally {
      button.disabled = false;
    }
  });
}

function say(holder, lines) {
  holder.replaceChildren(
    ...lines.map((line) => {
      const p = document.createElement("p");
      p.textContent = line;
      return p;
    }),
  );
}

function sentences(results) {
  if (results.error) return [results.error];
  const { browser, lens, stoppedAt, million, blocked } = results;
  const last = lens.at(-1);
  const lines = [];
  if (blocked) {
    lines.push("This page may not start a background worker here, so the browser’s RegExp can’t be timed without risking a freeze.");
  } else if (stoppedAt) {
    lines.push(`This browser’s RegExp was still going after 5 s at ${stoppedAt} repeated letters, so it was stopped.`);
  } else {
    const slowest = Math.max(...browser.map(({ ms }) => ms));
    lines.push(`This browser’s RegExp didn’t hang: ${duration(slowest)} at most, up to ${last.length} letters.`);
  }
  lines.push(`regex-lens took ${duration(last.ms)} at ${last.length} letters, and ${duration(million)} on 1,000,000 letters.`);
  lines.push("These times are from your own device, just now. Both include reading the pattern.");
  return lines;
}

/** Rounds up to 1, 2 or 5 times a power of ten. */
function roundUp(value) {
  const power = 10 ** Math.floor(Math.log10(value));
  return [1, 2, 5, 10].map((n) => n * power).find((n) => n >= value * 0.999);
}

function drawPlot({ browser, lens, stoppedAt }, width) {
  const [left, right, top, floor] = [58, width - 16, 24, 176];
  const slowest = Math.max(0, ...[...browser, ...lens].map(({ ms }) => ms));
  const most = stoppedAt || !slowest ? PATIENCE : roundUp(slowest);
  const lastLength = Math.max(stoppedAt ?? 0, lens.at(-1)?.length ?? 0, 30);
  const x = (length) => left + ((length - LENGTHS[0]) / (lastLength - LENGTHS[0])) * (right - left);
  const y = (ms) => floor - (ms / most) * (floor - top);
  const node = svg(width, 214);

  let grid = "";
  for (let i = 0; i <= 5; i++) {
    const ms = (most / 5) * i;
    grid += `M${left} ${y(ms)}H${right}`;
    node.append(words(left - 8, y(ms) + 4.5, 12.5, tick(ms, most), { anchor: "end" }));
  }
  const every = width < 440 ? 4 : 2;
  for (const length of LENGTHS) {
    if (length > lastLength || (length - LENGTHS[0]) % every) continue;
    grid += `M${x(length)} ${top}V${floor}`;
    node.append(words(x(length), floor + 18, 12.5, String(length)));
  }
  node.prepend(el("path", { d: grid, stroke: GRID }));
  node.append(words((left + right) / 2, floor + 35, 12.5, "repeated letters"));

  line(node, lens, x, y, BLUE, 5);
  const red = stoppedAt ? [...browser, { length: stoppedAt, ms: PATIENCE }] : browser;
  line(node, red, x, y, RED, 4);
  for (const { length, ms } of browser) node.append(el("circle", { cx: x(length), cy: y(ms), r: 4, fill: RED }));
  if (stoppedAt) {
    const [cx, cy] = [x(stoppedAt), y(PATIENCE)];
    node.append(el("path", { d: `M${cx - 8} ${cy - 8}l16 16m0 -16l-16 16`, stroke: RED, "stroke-width": 4 }));
  }
  if (lens.length) node.append(...names(stoppedAt, x, y, floor));
  return node;
}

function line(node, points, x, y, stroke, width) {
  if (points.length < 2) return;
  const d = `M${points.map(({ length, ms }) => `${x(length)} ${y(ms)}`).join("L")}`;
  node.append(el("path", { d, fill: "none", stroke, "stroke-width": width, "stroke-linejoin": "round" }));
}

function names(stoppedAt, x, y, floor) {
  const start = x(LENGTHS[0]) + 8;
  const red = stoppedAt ? "This browser’s RegExp: stopped at 5 s" : "This browser’s RegExp";
  return [
    words(stoppedAt ? x(stoppedAt) - 14 : start, stoppedAt ? y(PATIENCE) - 9 : 40, 13.5, red, {
      anchor: stoppedAt ? "end" : "start", kind: "strong halo", fill: RED,
    }),
    words(start, stoppedAt ? floor - 10 : 58, 13.5, "regex-lens", { anchor: "start", kind: "strong halo", fill: BLUE }),
  ];
}

function tick(ms, most) {
  if (most >= 1000) return `${+(ms / 1000).toFixed(1)} s`;
  return `${+ms.toPrecision(2)} ms`;
}
