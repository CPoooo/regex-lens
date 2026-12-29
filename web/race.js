// Times the browser's RegExp and regex-lens on the same texts, here and now.

import { engineBytes, raceWorker } from "./assets.js";
import { BLUE, GRID, RED } from "./colours.js";
import { el, svg, words } from "./svg.js";
import { duration } from "./words.js";

const PATIENCE = 5000;
const LENGTHS = [10, 12, 14, 16, 18, 20, 22, 24, 26, 28, 30, 32, 34, 36, 38, 40];
const MILLION = 1_000_000;
const NAMES = { lens: "regex-lens", browser: "This browser’s RegExp" };
const EMPTY = { browser: [], lens: [], stoppedAt: {}, million: null, blocked: false, error: null };

/** Asks a worker one thing. Resolves to its answer, or `{ stopped }` or `{ blocked }`. */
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

/** Starts a worker for each engine, or returns null if the page may not. */
async function startWorkers() {
  const workers = {};
  try {
    workers.browser = raceWorker();
    workers.lens = raceWorker();
    const module = await engineBytes();
    const answer = await ask(workers.lens, { module });
    if (answer.ready) return workers;
  } catch {
    // Not allowed here.
  }
  stopWorkers(workers);
  return null;
}

const stopWorkers = (workers) => Object.values(workers).forEach((worker) => worker.terminate());

/** The growing texts, one per length: the repeated piece, then the ending. */
const textOf = ({ repeat, ending }, length) => repeat.repeat(Math.ceil(length / [...repeat].length)) + ending;

/**
 * Runs the whole race. Calls `show` with the results so far after each time.
 * @returns the results: `{ browser: [{ length, ms }], lens: [...], stoppedAt: { browser, lens }, million, blocked, error }`
 */
async function runRace(entry, show) {
  const results = { ...EMPTY, browser: [], lens: [], stoppedAt: {} };
  const workers = await startWorkers();
  if (!workers) return { ...results, blocked: true };
  /** Times one engine on one length. Whether it finished. */
  const time = async (name, length) => {
    const answer = await ask(workers[name], { pattern: entry.pattern, text: textOf(entry, length) });
    if (answer.ms !== undefined) results[name].push({ length, ms: answer.ms });
    else if (answer.stopped) results.stoppedAt[name] = length;
    else results.error = `${NAMES[name]}: ${answer.error ?? "it stopped working"}.`;
    show(results);
    return answer.ms !== undefined;
  };
  try {
    for (const length of LENGTHS) {
      const finished = [await time("lens", length), await time("browser", length)];
      if (finished.includes(false)) break;
    }
    if (results.error || results.stoppedAt.lens) return results;
    const text = textOf(entry, MILLION - [...entry.ending].length);
    results.million = await ask(workers.lens, { pattern: entry.pattern, text });
  } finally {
    stopWorkers(workers);
  }
  return results;
}



/** Wires up the form and draws its empty plot. Nothing is timed until it is sent. */
export function setUpRace({ form, plot, result }) {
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
      latest = await runRace({ pattern, repeat, ending }, (results) => {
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

function sentences({ error, blocked, browser, lens, stoppedAt, million }) {
  if (blocked) return ["This page may not start a background worker here, so nothing can be timed without risking a freeze."];
  if (error) return [error];
  const lines = [];
  if (stoppedAt.browser) {
    lines.push(`This browser’s RegExp was still going after 5 s at ${stoppedAt.browser} repeated letters, so it was stopped.`);
  } else if (browser.length) {
    lines.push(`This browser’s RegExp didn’t hang: ${duration(slowest(browser))} at most, up to ${browser.at(-1).length} letters.`);
  }
  if (stoppedAt.lens) {
    lines.push(`regex-lens was still going after 5 s at ${stoppedAt.lens} letters, so it was stopped. This pattern is very large once its counts are written out.`);
  } else {
    const long = million.ms === undefined ? "didn’t finish 1,000,000 letters in 5 s" : `${duration(million.ms)} on 1,000,000 letters`;
    lines.push(`regex-lens took ${duration(lens.at(-1).ms)} at ${lens.at(-1).length} letters, and ${long}.`);
  }
  lines.push("These times are from your own device, just now. Both include reading the pattern.");
  return lines;
}

const slowest = (times) => Math.max(0, ...times.map(({ ms }) => ms));

/** Rounds up to 1, 2 or 5 times a power of ten. */
function roundUp(value) {
  const power = 10 ** Math.floor(Math.log10(value));
  return [1, 2, 5, 10].map((n) => n * power).find((n) => n >= value * 0.999);
}

function drawPlot({ browser, lens, stoppedAt }, width) {
  const [left, right, top, floor] = [58, width - 16, 24, 176];
  const longest = slowest([...browser, ...lens]);
  const stopped = stoppedAt.browser ?? stoppedAt.lens;
  const most = stopped || !longest ? PATIENCE : roundUp(longest);
  const lastLength = Math.max(stopped ?? 0, lens.at(-1)?.length ?? 0, 30);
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

  const drawn = (times, length) => (length ? [...times, { length, ms: PATIENCE }] : times);
  line(node, drawn(lens, stoppedAt.lens), x, y, BLUE, 5);
  line(node, drawn(browser, stoppedAt.browser), x, y, RED, 4);
  for (const { length, ms } of browser) node.append(el("circle", { cx: x(length), cy: y(ms), r: 4, fill: RED }));
  for (const [length, stroke] of [[stoppedAt.lens, BLUE], [stoppedAt.browser, RED]]) {
    if (!length) continue;
    const [cx, cy] = [x(length), y(PATIENCE)];
    node.append(el("path", { d: `M${cx - 8} ${cy - 8}l16 16m0 -16l-16 16`, stroke, "stroke-width": 4 }));
  }
  if (lens.length && !stoppedAt.lens) node.append(...names(stoppedAt.browser, x, y, floor));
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
