// The machine drawn as the chart's axis: one node per lane, with an arc for
// every move that isn't simply "on to the next lane".

import { INK, NOTE, PAPER } from "./colours.js";
import { clip, el, svg, words } from "./svg.js";
import { laneName, laneWords } from "./words.js";

const TRACKS = 4;
/** More arcs than this can't be told apart, so they aren't planned. */
const MOST_ARCS = 200;

/** Gives each arc a track so that no two on the same track overlap. */
export function planArcs(links) {
  const arcs = links
    .filter(({ from, to }) => to !== from + 1 && to !== from)
    .map(({ from, to }) => ({ from, to, low: Math.min(from, to), high: Math.max(from, to) }))
    .sort((a, b) => a.high - a.low - (b.high - b.low));
  const tracks = [];
  const crowded = arcs.length > MOST_ARCS;
  for (const arc of crowded ? [] : arcs) {
    const free = tracks.findIndex((used) => used.every((other) => arc.high < other.low || arc.low > other.high));
    arc.track = free < 0 ? tracks.length : free;
    (tracks[arc.track] ??= []).push(arc);
  }
  return {
    arcs,
    loops: links.filter(({ from, to }) => to === from).map(({ from }) => from),
    straight: links.filter(({ from, to }) => to === from + 1).map(({ from }) => from),
    dense: crowded || tracks.length > TRACKS,
  };
}

/**
 * @param badges Map from lane to `{ rank, colour, first }`, the places being read
 * @param hovered the lane under the pointer, or null
 */
export function drawSpine(run, plan, g, { badges, hovered, rows }) {
  const spine = g.phone ? 62 : g.side - 74;
  const point = (lane, off = 0) =>
    g.phone ? [(lane + 0.5) * g.lane, spine - off] : [spine + off, (lane + 0.5) * g.lane];
  const inView = ({ low, high }) => high >= rows.first && low <= rows.last;
  // With too many arcs to tell apart, only those of one lane are drawn.
  const best = [...badges].find(([, { first }]) => first)?.[0];
  const active = hovered ?? best;
  const wanted = (from, to) => !plan.dense || from === active || to === active;
  const node = g.phone ? svg(g.deep, g.side) : svg(g.side, g.deep);

  const steady = plan.straight
    .filter((from) => inView({ low: from, high: from + 1 }))
    .map((from) => `M${point(from)}L${point(from + 1)}`)
    .join("");
  node.append(el("path", { d: steady, stroke: INK, "stroke-width": 3, fill: "none" }));

  const arcs = plan.arcs.filter((arc) => inView(arc) && wanted(arc.from, arc.to));
  for (const [i, arc] of arcs.entries()) {
    const track = plan.dense ? Math.min(i, TRACKS - 1) : arc.track;
    drawArc(node, point, g, arc, track, hovered === arc.from || hovered === arc.to);
  }
  for (const lane of plan.loops) if (lane >= rows.first && lane <= rows.last) drawLoop(node, point, g, lane);
  for (let lane = rows.first; lane <= rows.last; lane++) {
    drawNode(node, point(lane), g, run.lanes[lane], badges.get(lane));
    drawLabel(node, g, run.lanes[lane], lane);
  }
  return node;
}

function drawArc(node, point, g, { from, to }, track, hot) {
  const out = g.badge + 9 + track * (g.phone ? 7 : 10);
  const down = to > from ? 1 : -1;
  const lean = (g.badge * 0.55 * down) / g.lane;
  const [a, b, c, d] = [
    point(from + lean, g.badge * 0.85),
    point(from + lean, out),
    point(to - lean, out),
    point(to - lean, g.badge + 3),
  ];
  const round = Math.min(8, out - g.badge * 0.85);
  const bend = (corner, before, after) =>
    `L${toward(corner, before, round)}Q${corner} ${toward(corner, after, round)}`;
  const path = `M${a}${bend(b, a, c)}${bend(c, b, d)}L${d}`;
  node.append(
    el("path", { d: path, fill: "none", stroke: INK, "stroke-width": hot ? 3.5 : 2 }),
    arrowHead(d, c),
  );
}

/** The point `distance` pixels from `corner` on the way to `other`. */
function toward([x, y], [toX, toY], distance) {
  const length = Math.hypot(toX - x, toY - y) || 1;
  const part = Math.min(1, distance / length);
  return [x + (toX - x) * part, y + (toY - y) * part];
}

function arrowHead([x, y], [fromX, fromY]) {
  const length = Math.hypot(x - fromX, y - fromY) || 1;
  const [ux, uy] = [(x - fromX) / length, (y - fromY) / length];
  const [backX, backY] = [x - ux * 8, y - uy * 8];
  return el("path", {
    d: `M${x + ux * 2} ${y + uy * 2}L${backX - uy * 4.5} ${backY + ux * 4.5}L${backX + uy * 4.5} ${backY - ux * 4.5}z`,
    fill: INK,
  });
}

function drawLoop(node, point, g, lane) {
  const side = 0.6 * g.badge;
  const reach = g.phone ? 27 : 46;
  const [a, b, c, d] = [
    point(lane + side / g.lane, g.badge * 0.8),
    point(lane + (side + 4) / g.lane, reach),
    point(lane - (side + 4) / g.lane, reach),
    point(lane - side / g.lane, g.badge * 0.8 + 2),
  ];
  node.append(el("path", { d: `M${a}C${b} ${c} ${d}`, fill: "none", stroke: INK, "stroke-width": 2.5 }));
  if (!g.phone) node.append(arrowHead(d, toward(d, c, 12)));
}

function drawNode(node, [x, y], g, { op }, badge) {
  const r = g.badge;
  const fill = badge?.first ? badge.colour : badge ? "#fff" : PAPER;
  const ring = { cx: x, cy: y, r, fill, stroke: badge?.colour ?? INK, "stroke-width": badge ? 3.5 : 2.25 };
  if (op === "look") {
    node.append(el("path", { d: `M${x} ${y - r}L${x + r} ${y}L${x} ${y + r}L${x - r} ${y}z`, fill, stroke: INK, "stroke-width": 2.25 }));
    return;
  }
  node.append(el("circle", ring));
  if (badge) node.append(rankOn([x, y], badge));
  else if (op === "match") node.append(el("circle", { ...ring, r: r - 5 }));
}

/** The number inside a badge. */
export function rankOn([x, y], { rank, colour, first }) {
  const size = rank > 99 ? 9 : rank > 9 ? 11 : 13.5;
  return words(x, y + size * 0.36, size, String(rank), { kind: "strong", fill: first ? "#fff" : colour });
}

function drawLabel(node, g, lane, row) {
  const name = laneName(lane);
  const title = el("title", {}, `${lane.label} ${laneWords(lane)}`);
  if (g.phone) {
    const room = Math.floor(g.lane / 6.6);
    const shown = clip(name, room);
    const size = [...shown].length > 2 ? Math.min(14, (g.lane - 2) / [...shown].length / 0.6) : 16;
    node.append(el("g", {}, title, words((row + 0.5) * g.lane, 18, size, shown, { kind: "code" })));
    return;
  }
  const y = (row + 0.5) * g.lane;
  const spine = g.side - 74;
  const shown = clip(name, 14);
  const size = [...shown].length > 8 ? 13 : 18;
  const wide = [...shown].length * size * 0.6;
  const label = words(spine - 28, y + size * 0.35, size, shown, { anchor: "end", kind: "code" });
  const meaning = laneWords(lane);
  node.append(el("g", {}, title, label));
  if (g.side > 300 && meaning && meaning.length * 7 < spine - 40 - wide) {
    node.append(words(0, y + 5, 13.5, meaning, { anchor: "start", fill: NOTE }));
  }
}
