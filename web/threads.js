// The lines on the paper: every place that was read, and how it got there.

import { INK, NOTE, PAPER, PENS, RED } from "./colours.js";
import { el } from "./svg.js";
import { rankOn } from "./spine.js";

/**
 * Picks a pen for each try, by where in the text it began. The winner is red.
 * One that never took a letter stays grey, or every start would have a colour.
 * @returns a function from a thread's slots to its colour
 */
export function choosePens(run) {
  const pens = new Map();
  if (run.result) pens.set(run.result[0], RED);
  let used = 0;
  for (const step of run.steps) {
    for (const { slots, fate } of step.threads) {
      if (fate === "on" && !pens.has(slots[0])) pens.set(slots[0], PENS[used++ % PENS.length]);
    }
  }
  return (slots) => pens.get(slots[0]) ?? NOTE;
}

/** Collects strokes that share a look into one path each. */
class Strokes {
  #paths = new Map();

  add(d, colour, width, { ahead = false, faint = false } = {}) {
    const key = `${colour} ${width} ${ahead} ${faint}`;
    if (!this.#paths.has(key)) this.#paths.set(key, { colour, width, ahead, faint, d: [] });
    this.#paths.get(key).d.push(d);
  }

  /** Thick strokes last, so the winner lies on top. */
  drawInto(node) {
    for (const { colour, width, ahead, faint, d } of [...this.#paths.values()].sort((a, b) => a.width - b.width)) {
      const style = { d: d.join(""), stroke: colour, "stroke-width": width, fill: "none", "stroke-linecap": "round" };
      if (ahead) Object.assign(style, { opacity: 0.55, "stroke-dasharray": "0.1 6", "stroke-width": width });
      if (faint) style.opacity = 0.5;
      node.append(el("path", style));
    }
  }
}

/**
 * Draws the steps in view. Those after `current` are dotted: they are known,
 * but not reached yet.
 */
export function drawThreads(node, run, g, pen, current, { from, to, rows }) {
  const strokes = new Strokes();
  const marks = new Strokes();
  const later = run.steps[current].column;
  const visible = (a, b) => Math.max(a, b) >= rows.first && Math.min(a, b) <= rows.last;

  for (const [index, step] of run.steps.entries()) {
    if (step.column < from - 1 || step.column > to + 1) continue;
    const before = run.steps[index - 1];
    const ahead = step.column > later;

    if (before?.canStartLater && step.canStartLater) {
      strokes.add(`M${g.middle(before.column, 0)}L${g.middle(step.column, 0)}`, INK, 3, { ahead });
    }
    if (step.canStartLater && !ahead) marks.add(dot(g, step.column, 0), INK, g.dot * 2);

    for (const thread of step.threads) {
      const start = cameFrom(before, thread);
      if (!visible(start ?? thread.lane, thread.lane)) continue;
      // A try refused at its first letter is only a cross. There can be one
      // for every alternative at every letter.
      const stillborn = !hasParent(thread) && thread.fate === "refused";
      const colour = stillborn ? NOTE : pen(thread.slots);
      if (!stillborn) strokes.add(route(run, g, step.column, start, thread), colour, thread.wins ? 5 : 2.75, { ahead });
      if (thread.fate === "matched") marks.add(ring(g, step.column, thread.lane), colour, 3);
      else if (!ahead) drawFate(marks, g, step.column, thread, colour);
    }
    if (ahead) continue;
    for (const { from: rank, lane } of step.joins) {
      const thread = before.threads[rank];
      strokes.add(`M${g.middle(before.column, thread.lane)}L${g.middle(step.column, lane)}`, pen(thread.slots), 1.5, { faint: true });
    }
    for (const check of step.checks) drawCheck(strokes, marks, run, g, before, step, check, pen);
  }
  strokes.drawInto(node);
  marks.drawInto(node);
}

const hasParent = ({ from }) => from !== null && from.from !== null;

/** The lane a thread was on one step earlier, or null for the very first ones. */
function cameFrom(before, thread) {
  if (hasParent(thread)) return before.threads[thread.from.from].lane;
  return before?.canStartLater ? 0 : null;
}

/** From the last column to this one, by way of any checks that were passed. */
function route(run, g, column, start, thread) {
  const stops = [...(thread.from?.via ?? []).map((id) => run.laneOf.get(id)), thread.lane];
  const points = stops.map((lane) => g.middle(column, lane));
  if (start !== null) points.unshift(g.middle(column - 1, start));
  return points.length > 1 ? `M${points.join("L")}` : "";
}

function drawFate(marks, g, column, { lane, fate }, colour) {
  if (fate === "on") marks.add(dot(g, column, lane), colour, g.dot * 2);
  else if (fate === "refused") marks.add(cross(g, column, lane), colour, 2.6);
  else marks.add(bar(g, column, lane), colour, 3);
}

/** A check that failed gets its own line and a cross; one that passed, a diamond on the line. */
function drawCheck(strokes, marks, run, g, before, step, check, pen) {
  const [x, y] = g.middle(step.column, check.lane);
  if (check.passed) {
    marks.add(diamond(x, y, g.dot), INK, 2);
    return;
  }
  const parent = check.from === null ? null : before.threads[check.from];
  const colour = parent ? pen(parent.slots) : NOTE;
  if (parent) {
    strokes.add(route(run, g, step.column, parent.lane, { lane: check.lane, from: check }), colour, 2.75);
  }
  marks.add(cross(g, step.column, check.lane), colour, 2.6);
}

/** Big numbered badges on the column being read. */
export function drawBadges(node, g, column, badges, rows) {
  for (const [lane, badge] of badges) {
    if (lane < rows.first || lane > rows.last) continue;
    const [x, y] = g.middle(column, lane);
    const { colour, first } = badge;
    node.append(
      el("circle", { cx: x, cy: y, r: g.badge, fill: first ? colour : "#fff", stroke: colour, "stroke-width": 3.5 }),
      rankOn([x, y], badge),
    );
  }
}

const dot = (g, column, lane) => {
  const [x, y] = g.middle(column, lane);
  return `M${x} ${y}h.01`;
};

const cross = (g, column, lane) => {
  const [x, y] = g.middle(column, lane);
  const r = g.dot;
  return `M${x - r} ${y - r}l${2 * r} ${2 * r}m0 ${-2 * r}l${-2 * r} ${2 * r}`;
};

const bar = (g, column, lane) => {
  const [x, y] = g.middle(column, lane);
  return g.phone ? `M${x - 6} ${y}h12` : `M${x} ${y - 6}v12`;
};

const ring = (g, column, lane) => {
  const [x, y] = g.middle(column, lane);
  const r = 7;
  return `M${x - r} ${y}a${r} ${r} 0 1 0 ${2 * r} 0a${r} ${r} 0 1 0 ${-2 * r} 0`;
};

const diamond = (x, y, r) => `M${x} ${y - r}l${r} ${r}l${-r} ${r}l${-r} ${-r}z`;

/** Small pictures of the marks, for the legend. */
export function mark(kind, colour = INK) {
  const picture = el("svg", { width: 20, height: 20, viewBox: "0 0 20 20", "aria-hidden": "true" });
  const stroke = (d, width) => el("path", { d, stroke: colour, "stroke-width": width, fill: "none" });
  const shapes = {
    refused: () => stroke("M5 5l10 10m0 -10l-10 10", 2.6),
    dropped: () => stroke("M10 4v12", 3),
    match: () => stroke("M3 10a7 7 0 1 0 14 0a7 7 0 1 0 -14 0", 3),
    check: () => stroke("M10 4l6 6l-6 6l-6 -6z", 2),
    table: () => stroke("M2 10h16", 3),
    built: () => el("path", { d: "M10 2l8 8l-8 8l-8 -8z", fill: RED }),
    first: () => el("circle", { cx: 10, cy: 10, r: 9, fill: RED }),
  };
  picture.append(shapes[kind]());
  if (kind === "first") picture.append(rankOn([10, 10], { rank: 1, colour: PAPER, first: true }));
  return picture;
}
