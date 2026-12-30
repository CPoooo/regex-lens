// The strip chart: six panes in one scrolling box. The text, the pattern and
// the box numbers stick to its edges while the threads scroll between them.
// Only what is in view is drawn.

import { GRID, INK, NOTE, PINK, RED, YELLOW } from "./colours.js";
import { layOut } from "./geometry.js";
import { heldGroups, shownSlots } from "./run.js";
import { drawSpine, planArcs } from "./spine.js";
import { clip, el, svg, words } from "./svg.js";
import { choosePens, drawBadges, drawThreads } from "./threads.js";
import { glyph, groupName } from "./words.js";

const PANES = ["corner", "text", "lanes", "body", "caption", "numbers"];
const MOST_GROUP_ROWS = 3;

export class Chart {
  #box;
  #panes = {};
  #run = null;
  #found = [];
  #step = 0;
  #hovered = null;
  #frame = 0;
  #onStep;

  /** @param onStep called with the step a pointer picked */
  constructor(box, onStep) {
    this.#box = box;
    this.#onStep = onStep;
    for (const name of PANES) {
      const pane = document.createElement("div");
      pane.className = `pane ${name}`;
      this.#panes[name] = pane;
      box.append(pane);
    }
    for (const name of ["corner", "body", "caption", "numbers"]) this.#panes[name].ariaHidden = "true";
    const slider = { role: "slider", tabindex: 0, "aria-label": "Letter being read", "aria-valuemin": 1 };
    for (const [key, value] of Object.entries(slider)) this.#panes.text.setAttribute(key, value);
    box.addEventListener("scroll", () => this.#drawSoon(), { passive: true });
    new ResizeObserver(() => this.#layOut()).observe(box.parentElement);
    this.#listen();
  }

  /** @param found the matches before this one, as [start, end] */
  show(run, step, found) {
    this.#run = run;
    this.#found = found;
    this.#hovered = null;
    this.plan = planArcs(run.links);
    this.pen = choosePens(run);
    this.groupRows = countGroupRows(run);
    this.#step = step;
    this.#box.scrollTo(0, 0);
    this.#layOut();
    this.#reveal(true);
    this.#draw();
  }

  go(step) {
    this.#step = step;
    this.#reveal(false);
    this.#draw();
  }

  /** The places being read at the current step: Map from lane to badge. */
  badges() {
    const step = this.#run.steps[this.#step];
    const badges = new Map();
    for (const [i, thread] of step.threads.entries()) {
      if (thread.fate === "dropped") continue;
      badges.set(thread.lane, { rank: i + 1, colour: this.pen(thread.slots), first: i === 0 });
    }
    if (step.canStartLater) badges.set(0, { rank: badges.size + 1, colour: INK, first: false });
    return badges;
  }

  #layOut() {
    if (!this.#run) return;
    // The box is as wide as what's in it, so the room comes from around it.
    const { marginLeft, marginRight } = getComputedStyle(this.#box);
    const room = this.#box.parentElement.clientWidth - parseFloat(marginLeft) - parseFloat(marginRight);
    this.g = layOut(this.#run, this.groupRows, room);
    this.#box.classList.toggle("tall", this.g.phone);
    this.#draw();
  }

  #drawSoon() {
    cancelAnimationFrame(this.#frame);
    this.#frame = requestAnimationFrame(() => this.#draw());
  }

  #view() {
    const { g } = this;
    const box = this.#box;
    const [along, across] = g.phone ? [box.scrollTop, box.scrollLeft] : [box.scrollLeft, box.scrollTop];
    const [long, deep] = g.phone ? [box.clientHeight, box.clientWidth] : [box.clientWidth, box.clientHeight];
    const window = (from, size, unit, count) => ({
      first: Math.max(0, Math.floor(from / unit) - 2),
      last: Math.min(count - 1, Math.ceil((from + size) / unit) + 2),
    });
    const columns = window(along, long, g.step, g.columns);
    return { from: columns.first, to: columns.last, rows: window(across, deep, g.lane, g.lanes) };
  }

  /** Scrolls the box, never the page, so that the current column can be seen. */
  #reveal(centre) {
    const { g } = this;
    if (!g) return;
    const box = this.#box;
    const column = this.#run.steps[this.#step].column;
    const size = (g.phone ? box.clientHeight : box.clientWidth) - g.side;
    const middle = (column + 0.5) * g.step;
    const now = g.phone ? box.scrollTop : box.scrollLeft;
    const margin = Math.min(3 * g.step, size / 3);
    let to = now;
    if (centre && (middle < now + margin || middle > now + size - margin)) to = middle - size / 2;
    else if (middle < now + margin) to = middle - margin;
    else if (middle > now + size - margin) to = middle - size + margin;
    if (to !== now) box.scrollTo(g.phone ? { top: to } : { left: to });
    this.#revealLane();
  }

  /** The same for the lane of the place that comes first. */
  #revealLane() {
    const { g } = this;
    const box = this.#box;
    const best = this.#run.steps[this.#step].threads[0];
    if (!best) return;
    const size = g.phone ? box.clientWidth - g.head - g.foot : box.clientHeight - g.head - g.foot;
    const middle = (best.lane + 0.5) * g.lane;
    const now = g.phone ? box.scrollLeft : box.scrollTop;
    const to = middle < now + g.lane ? middle - g.lane : middle > now + size - g.lane ? middle - size + g.lane : now;
    if (to !== now) box.scrollTo(g.phone ? { left: to } : { top: to });
  }

  #draw() {
    if (!this.g) return;
    const view = this.#view();
    const badges = this.badges();
    this.#panes.text.ariaValueMax = this.#run.steps.length;
    this.#panes.text.ariaValueNow = this.#step + 1;
    const set = (name, node) => this.#panes[name].replaceChildren(...[node].flat());
    set("corner", this.#corner());
    set("text", this.#text(view));
    set("lanes", drawSpine(this.#run, this.plan, this.g, { badges, hovered: this.#hovered, rows: view.rows }));
    set("body", this.#body(view, badges));
    set("caption", this.#caption());
    set("numbers", this.#numbers(view));
  }

  #corner() {
    if (this.g.phone) return svg(this.g.head, this.g.side, words(20, 18, 12, "Text"));
    const { labels, head, side } = this.g;
    return svg(
      side,
      head,
      words(0, labels + 22, 13.5, "Text", { anchor: "start" }),
      words(0, labels + 41, 13.5, this.#hint(), { anchor: "start", fill: NOTE }),
    );
  }

  #hint() {
    if (this.g.side < 300) return "drag to scrub";
    return this.plan.dense ? "point at a place to see its moves" : "drag the yellow column to scrub";
  }

  #caption() {
    if (this.g.phone) return svg(this.g.foot, this.g.side, words(20, 18, 12, "Box"));
    return svg(
      this.g.side,
      this.g.foot,
      words(0, 21, 13.5, "Box number", { anchor: "start", kind: "strong" }),
      words(0, 40, 13.5, this.g.side > 300 ? "same fingers down, same box" : "same fingers, same box", { anchor: "start", fill: NOTE }),
    );
  }

  #grid({ from, to, rows }) {
    const { g } = this;
    let d = "";
    for (let column = from; column <= to + 1; column++) {
      d += `M${g.at(column, rows.first)}L${g.at(column, rows.last + 1)}`;
    }
    for (let row = rows.first; row <= rows.last + 1; row++) d += `M${g.at(from, row)}L${g.at(to + 1, row)}`;
    return el("path", { d, stroke: GRID, fill: "none" });
  }

  #body(view, badges) {
    const { g } = this;
    const { column } = this.#run.steps[this.#step];
    const node = svg(...g.pane(g.long, g.deep));
    node.append(
      this.#grid(view),
      el("rect", { ...g.band(column, 1, 0, g.deep), fill: YELLOW }),
    );
    drawThreads(node, this.#run, g, this.pen, this.#step, view);
    drawBadges(node, g, column, badges, view.rows);
    return node;
  }

  #text({ from, to }) {
    const { g } = this;
    const { symbols } = this.#run;
    const step = this.#run.steps[this.#step];
    const node = svg(...g.pane(g.long, g.head));
    const [top, bottom] = g.phone ? [6, g.head] : [g.labels, g.labels + 46];
    let lines = "";
    for (let column = from; column <= to + 1; column++) {
      const { x, y, width, height } = g.band(column, 0, top, g.head);
      lines += `M${x} ${y}l${width} ${height}`;
    }
    node.append(el("path", { d: lines, stroke: GRID }));
    for (const { first, count } of this.#held()) {
      node.append(el("rect", { ...g.band(first, count, top, bottom), fill: PINK }));
    }
    node.append(el("rect", { ...g.band(step.column, 1, top, g.head), fill: YELLOW }));
    node.append(el("rect", { ...g.band(step.column, 1, top, bottom), fill: INK }));
    for (let column = from; column <= Math.min(to, symbols.length); column++) {
      node.append(this.#letter(column, column === step.column));
    }
    if (!g.phone) node.append(...this.#groupLabels());
    for (const [start, end] of this.#found) node.append(this.#underline(start, end, NOTE, 3));
    const slots = shownSlots(this.#run, step);
    if (slots.length) {
      const line = this.#underline(slots[0], slots[1] ?? step.at, this.pen(slots), 5);
      if (slots === this.#run.result) line.dataset.match = slots.slice(0, 2);
      node.append(line);
    }
    return node;
  }

  #letter(column, current) {
    const { g } = this;
    const symbol = this.#run.symbols[column];
    const reached = column >= this.#run.steps[0].column;
    const fill = current ? "#fff" : reached ? INK : NOTE;
    const [x, y] = g.phone ? [23, (column + 0.5) * g.step] : [(column + 0.5) * g.step, g.labels + 23];
    if (!symbol) return words(x, y + 4, 11.5, "end", { fill });
    if (symbol.text === " ") {
      // The common one gets a drawn mark, as fonts disagree about ␣.
      return el("path", { d: `M${x - 7} ${y + 2}v6h14v-6`, fill: "none", stroke: fill, "stroke-width": 2 });
    }
    const shown = glyph(symbol.text);
    const size = shown.length > 2 && /^[0-9A-F]+$/.test(shown) ? 9 : g.phone ? 17 : g.step < 36 ? 20 : 24;
    return words(x, y + size * 0.35, size, shown, { kind: "code", fill });
  }

  /** From one byte offset to another, along the outer edge of the text. */
  #underline(start, end, colour, width) {
    const { g } = this;
    const [first, last] = [this.#columnOf(start), this.#columnOf(end)];
    const across = g.phone ? 3 : g.labels + 49;
    const from = first * g.step + 1.5;
    const to = Math.max(last * g.step - 1.5, from);
    const d = g.phone ? `M${across} ${from}V${to}` : `M${from} ${across}H${to}`;
    return el("path", { d, stroke: colour, "stroke-width": width, fill: "none", "stroke-linecap": first === last ? "round" : "butt" });
  }

  #columnOf(at) {
    const { symbols } = this.#run;
    let [low, high] = [0, symbols.length];
    while (low < high) {
      const middle = (low + high) >> 1;
      if (symbols[middle].at < at) low = middle + 1;
      else high = middle;
    }
    return low;
  }

  #held() {
    return heldGroups(this.#run, this.#run.steps[this.#step]).map((held) => {
      const first = this.#columnOf(held.start);
      return { ...held, first, count: this.#columnOf(held.end) - first };
    });
  }

  #groupLabels() {
    const { g } = this;
    return stack(this.#held()).flatMap(({ row, ...held }) => {
      const y = g.labels - 6 - row * 18;
      const [left, width] = [held.first * g.step, held.count * g.step];
      const long = `${groupName(held)}${held.open ? ", so far" : ""}`;
      const fits = (text) => text.length * 7.2 < width - 4;
      const text = [long, groupName(held), String(held.group)].find(fits) ?? clip(String(held.group), 3);
      const line = el("path", { d: `M${left + 2} ${y + 4}h${width - 4}`, stroke: RED, "stroke-width": 1.5 });
      const label = words(left + width / 2, y, 13, text);
      return this.groupRows > 1 ? [line, label] : [label];
    });
  }

  #numbers({ from, to }) {
    const { g } = this;
    const { steps } = this.#run;
    const node = svg(...g.pane(g.long, g.foot));
    const current = steps[this.#step];
    node.append(el("rect", { ...g.band(current.column, 1, 0, g.foot), fill: YELLOW }));
    let known = -1;
    for (const [index, step] of steps.entries()) {
      const { move, column } = step;
      if (!move) continue;
      const fresh = move.from > known;
      known = Math.max(known, move.from);
      if (column < from || column > to) continue;
      const ahead = index > this.#step;
      node.append(...this.#number(column, move.from, fresh, ahead));
      if (!ahead && index < steps.length - 1) node.append(this.#joint(column, move.built));
    }
    return node;
  }

  #number(column, box, fresh, ahead) {
    const { g } = this;
    const [x, y] = g.phone ? [20, (column + 0.5) * g.step] : [(column + 0.5) * g.step, 24];
    const [w, h] = g.phone ? [30, g.step - 5] : [Math.min(32, g.step - 6), 30];
    const frame = el("rect", {
      x: x - w / 2, y: y - h / 2, width: w, height: h,
      fill: fresh && !ahead ? INK : "#fff", stroke: INK, "stroke-width": 2,
    });
    if (ahead) {
      frame.setAttribute("stroke-dasharray", "3 3");
      frame.setAttribute("opacity", 0.45);
      return [frame];
    }
    const size = Math.min(16, (w - 3) / String(box).length / 0.6);
    return [frame, words(x, y + size * 0.36, size, String(box), { kind: "code", fill: fresh ? "#fff" : INK })];
  }

  /** Between two boxes: was the move worked out, or already in the table? */
  #joint(column, built) {
    const { g } = this;
    const [x, y] = g.phone ? [20, (column + 1) * g.step] : [(column + 1) * g.step, 24];
    const r = g.phone || g.step < 36 ? 5 : 7;
    if (built) return el("path", { d: `M${x} ${y - r}l${r} ${r}l${-r} ${r}l${-r} ${-r}z`, fill: RED, stroke: "#eef6ea", "stroke-width": 1.5 });
    return el("path", { d: g.phone ? `M${x} ${y - 3}v6` : `M${x - 4} ${y}h8`, stroke: INK, "stroke-width": 3 });
  }

  #listen() {
    const { text, body, numbers, lanes } = this.#panes;
    let dragging = false;
    const pick = (event) => {
      if (!this.g) return;
      const edge = body.getBoundingClientRect();
      const along = this.g.phone ? event.clientY - edge.top : event.clientX - edge.left;
      const column = Math.floor(along / this.g.step);
      const { steps } = this.#run;
      this.#onStep(Math.max(0, Math.min(steps.length - 1, column - steps[0].column)));
    };
    for (const pane of [text, body, numbers]) {
      pane.addEventListener("pointerdown", (event) => {
        // A finger on the threads scrolls them; its tap arrives as a click.
        if (event.button || (pane === body && event.pointerType !== "mouse")) return;
        dragging = true;
        pane.setPointerCapture(event.pointerId);
        pick(event);
      });
      pane.addEventListener("pointermove", (event) => dragging && pick(event));
      for (const end of ["pointerup", "pointercancel"]) pane.addEventListener(end, () => (dragging = false));
    }
    body.addEventListener("click", pick);

    const hover = (lane) => {
      if (lane === this.#hovered) return;
      this.#hovered = lane;
      this.#draw();
    };
    lanes.addEventListener("pointermove", (event) => {
      const edge = lanes.getBoundingClientRect();
      const across = this.g.phone ? event.clientX - edge.left : event.clientY - edge.top;
      hover(Math.min(this.g.lanes - 1, Math.max(0, Math.floor(across / this.g.lane))));
    });
    lanes.addEventListener("pointerleave", () => hover(null));
  }
}

/** Puts nested groups on rows of their own, the outermost furthest from the text. */
function stack(held) {
  const rows = [];
  const placed = [];
  for (const group of held.filter(({ count }) => count > 0).sort((a, b) => a.count - b.count)) {
    const clear = (row) => row.every((other) => group.first >= other.first + other.count || other.first >= group.first + group.count);
    let row = rows.findIndex(clear);
    if (row < 0) row = rows.push([]) - 1;
    rows[row].push(group);
    if (row < MOST_GROUP_ROWS) placed.push({ ...group, row });
  }
  return placed;
}

/** Rows needed at any step, so the chart doesn't jump while it plays. */
function countGroupRows(run) {
  let most = run.groups.length > 1 ? 1 : 0;
  for (const step of run.steps) {
    const held = heldGroups(run, step).map(({ start, end }) => ({ first: start, count: end - start }));
    for (const { row } of stack(held)) most = Math.max(most, row + 1);
  }
  return most;
}
