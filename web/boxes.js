// The DFA's table as far as it has been filled in: a row of boxes and the
// moves between them. Moves to a neighbour go straight across; the rest run
// underneath, each on a track of its own.

import { GRID, INK, NOTE, RED } from "./colours.js";
import { clip, el, svg, words } from "./svg.js";
import { BEFORE, glyph, laneName } from "./words.js";

const TOP = 42;
const DEEP = 152;
const TRACK = 24;
const MOST_TRACKS = 5;
/** Lanes that fit in a box with their names readable. */
const MOST_ROWS = 10;

const ROOMY = { box: 72, gap: 104, size: 13.5, room: 11 };
const TIGHT = { box: 56, gap: 72, size: 12, room: 8 };

/** Draws every box met up to step `index` into `holder` and scrolls to the current one. */
export function drawBoxes(holder, run, index, phone) {
  const sizes = phone ? TIGHT : ROOMY;
  const move = run.steps[index].move;
  if (!move) {
    holder.replaceChildren();
    return;
  }
  const moves = gather(run, index);
  const count = 1 + Math.max(...moves.flatMap(({ from, to }) => [from, to]));
  const under = assignTracks(moves, move);
  const tracks = Math.max(0, ...under.map(({ track }) => track + 1));
  const width = 4 + count * (sizes.box + sizes.gap);
  const node = svg(width, TOP + DEEP + 8 + tracks * TRACK + 8);
  const left = (box) => 2 + box * (sizes.box + sizes.gap);

  for (const one of moves) if (Math.abs(one.from - one.to) <= 1) drawNear(node, left, sizes, one);
  for (const one of under.toSorted((a, b) => a.hot - b.hot)) drawUnder(node, left, sizes, one);
  for (let box = 0; box < count; box++) drawBox(node, left(box), sizes, run, box, box === move.from);
  holder.replaceChildren(node);

  const middle = left(move.from) + (sizes.box + sizes.gap) / 2;
  holder.scrollLeft = middle - holder.clientWidth / 2;
}

/** One entry per pair of boxes, with the letters that made the move. */
function gather(run, index) {
  const moves = new Map();
  for (const step of run.steps.slice(0, index + 1)) {
    if (!step.move) continue;
    const { from, to } = step.move;
    const key = `${from} ${to}`;
    if (!moves.has(key)) moves.set(key, { from, to, letters: new Set(), hot: false });
    moves.get(key).letters.add(letterName(step.symbol));
  }
  const { from, to } = run.steps[index].move;
  moves.get(`${from} ${to}`).hot = true;
  return [...moves.values()];
}

const letterName = (symbol) => (symbol?.text === " " ? "space" : symbol ? glyph(symbol.text) : "end");

function lettersIn(letters, room) {
  const names = [...letters];
  let text = names[0];
  for (const [i, name] of names.entries()) {
    if (i === 0) continue;
    if (`${text} ${name}…`.length > room) return `${text}…`;
    text += ` ${name}`;
  }
  return clip(text, room);
}

/** Moves that jump over a box. When there are too many, only those of the current one. */
function assignTracks(moves, current) {
  const far = moves.filter(({ from, to }) => Math.abs(from - to) > 1);
  const placed = place(far);
  if (Math.max(0, ...placed.map(({ track }) => track)) < MOST_TRACKS) return placed;
  return place(far.filter(({ from, to }) => from === current.from || to === current.from)).filter(
    ({ track, hot }) => hot || track < MOST_TRACKS,
  );
}

function place(moves) {
  const ends = [];
  const spans = moves.map((move) => ({ ...move, low: Math.min(move.from, move.to), high: Math.max(move.from, move.to) }));
  // The current move first, so it is always among the tracks that are kept.
  spans.sort((a, b) => b.hot - a.hot || a.high - a.low - (b.high - b.low) || a.low - b.low);
  for (const span of spans) {
    let track = ends.findIndex((used) => used.every(({ low, high }) => span.low > high || span.high < low));
    if (track < 0) track = ends.push([]) - 1;
    ends[track].push(span);
    span.track = track;
  }
  return spans;
}

function arrow(node, d, [x, y], [ux, uy], hot) {
  const colour = hot ? RED : INK;
  const size = hot ? 6 : 5;
  const [backX, backY] = [x - ux * size * 2, y - uy * size * 2];
  node.append(
    el("path", { d, fill: "none", stroke: colour, "stroke-width": hot ? 4 : 2.25, "stroke-linejoin": "round" }),
    el("path", {
      d: `M${x} ${y}L${backX - uy * size} ${backY + ux * size}L${backX + uy * size} ${backY - ux * size}z`,
      fill: colour,
    }),
  );
}

function drawNear(node, left, sizes, { from, to, letters, hot }) {
  const { box, gap, size, room } = sizes;
  const name = (x, y, anchor, fit) => {
    node.append(words(x, y, size, lettersIn(letters, fit), { anchor, kind: "code", fill: hot ? RED : INK }));
  };
  if (from === to) {
    const x = left(from) + box;
    arrow(node, `M${x} ${TOP + 40}C${x + 34} ${TOP + 40} ${x + 34} ${TOP + 12} ${x + 9} ${TOP + 12}`, [x + 1, TOP + 12], [-1, 0], hot);
    name(x + 31, TOP + 30, "start", Math.floor((gap - 34) / size / 0.6));
    return;
  }
  const forward = to > from;
  const start = left(Math.min(from, to)) + box;
  const y = TOP + (forward ? 82 : 128);
  const [tail, tip] = forward ? [start, start + gap - 2] : [start + gap, start + 2];
  arrow(node, `M${tail} ${y}H${tip + (forward ? -8 : 8)}`, [tip, y], [forward ? 1 : -1, 0], hot);
  name(start + gap / 2, y - 9, "middle", room);
}

function drawUnder(node, left, sizes, { from, to, letters, hot, track }) {
  const { box, size } = sizes;
  const floor = TOP + DEEP;
  const y = floor + 18 + track * TRACK;
  // Leaving on the right half and arriving on the left half keeps them apart.
  const start = left(from) + box * 0.72;
  const end = left(to) + box * 0.28;
  arrow(node, `M${start} ${floor}V${y}H${end}V${floor + 9}`, [end, floor + 1], [0, -1], hot);
  const text = lettersIn(letters, 16);
  const wide = [...text].length * size * 0.6 + 12;
  const centre = (start + end) / 2;
  node.append(
    el("rect", { x: centre - wide / 2, y: y - 9, width: wide, height: 18, fill: "#eef6ea" }),
    words(centre, y + size * 0.35, size, text, { kind: "code", fill: hot ? RED : INK }),
  );
}

function drawBox(node, x, { box, size }, run, id, current) {
  const state = run.boxes[id];
  const middle = x + box / 2;
  const note = state.dead ? "no way on" : run.needsBefore ? BEFORE[state.before] : "";
  node.append(
    words(middle, 20, 21, String(id), { kind: "code" }),
    words(middle, 36, 11.5, note, { fill: NOTE }),
    el("rect", { x, y: TOP, width: box, height: DEEP, fill: "#fff", stroke: INK, "stroke-width": current ? 4 : 2 }),
  );
  const inside = new Set(state.nfa);
  const room = Math.floor((box - 10) / size / 0.6);
  const bar = (lane, y, height) => {
    const name = clip(laneName(lane), room);
    node.append(
      el("rect", { x: x + 4, y: y - height / 2, width: box - 8, height, fill: INK }),
      words(middle, y + 4.5, Math.min(size, height - 1), name, { kind: "code", fill: "#fff" }),
    );
  };
  if (run.lanes.length > MOST_ROWS) listPlaces(node, middle, run.lanes.filter(({ id }) => inside.has(id)), bar);
  else likeColumn(node, middle, run.lanes, inside, bar);
}

/** The box as a small copy of its column, gaps included. */
function likeColumn(node, middle, lanes, inside, bar) {
  const row = DEEP / lanes.length;
  let gaps = "";
  for (const [i, lane] of lanes.entries()) {
    const y = TOP + (i + 0.5) * row;
    if (inside.has(lane.id)) bar(lane, y, Math.min(20, row - 3));
    else gaps += `M${middle - 5} ${y}h10`;
  }
  node.append(el("path", { d: gaps, stroke: GRID, "stroke-width": 2 }));
}

/** Only the places in use, when the whole column would be too small to read. */
function listPlaces(node, middle, lanes, bar) {
  const row = 16.5;
  const shown = lanes.length > 9 ? lanes.slice(0, 8) : lanes;
  for (const [i, lane] of shown.entries()) bar(lane, TOP + 2 + (i + 0.5) * row, row - 2.5);
  if (lanes.length > shown.length) {
    node.append(words(middle, TOP + DEEP - 6, 11.5, `${lanes.length - shown.length} more`));
  }
}
