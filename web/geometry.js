// Sizes and places on the strip chart. "Along" is the way the text runs and
// "across" is the way the pattern runs: right and down on a wide screen, down
// and right on a phone. Everything else draws through here, once for both.

const PHONE = 700;

/** Lays out a run for a chart `width` by `height` pixels. */
export function layOut(run, groupRows, width) {
  const phone = width <= PHONE;
  const columns = run.symbols.length + 1;
  const lanes = run.lanes.length;
  return phone ? tall(columns, lanes, groupRows, width) : wide(columns, lanes, groupRows, width);
}

function wide(columns, lanes, groupRows, width) {
  const side = width >= 1150 ? 310 : 210;
  const lane = lanes > 12 ? 28 : 32;
  const step = Math.floor(Math.min(42, Math.max(30, (width - side - 1) / columns)));
  const labels = groupRows * 18 + 6;
  return geometry({
    phone: false,
    columns,
    lanes,
    step,
    lane,
    side,
    labels,
    head: labels + 54,
    foot: 46,
    badge: lane > 30 ? 13 : 11.5,
    dot: 4.5,
  });
}

function tall(columns, lanes, _groupRows, width) {
  const side = 40;
  const foot = 40;
  const fit = (width - side - foot - 1) / lanes;
  return geometry({
    phone: true,
    columns,
    lanes,
    step: 28,
    lane: Math.floor(Math.min(80, Math.max(33, fit))),
    side: 92,
    labels: 0,
    head: side,
    foot,
    badge: 11.5,
    dot: 4,
  });
}

/**
 * `side` is the depth of the pane that holds the pattern, `head` of the one
 * that holds the text, `foot` of the one that holds the box numbers.
 */
function geometry(sizes) {
  const { phone, columns, lanes, step, lane } = sizes;
  const long = columns * step;
  const deep = lanes * lane;
  return {
    ...sizes,
    long,
    deep,
    /** The point `along` columns and `across` lanes in, as [x, y]. */
    at: (along, across) => (phone ? [across * lane, along * step] : [along * step, across * lane]),
    /** The middle of a cell. */
    middle: (column, row) =>
      phone ? [(row + 0.5) * lane, (column + 0.5) * step] : [(column + 0.5) * step, (row + 0.5) * lane],
    /** A rectangle `count` columns long, `from`..`to` pixels across. */
    band: (column, count, from, to) =>
      phone
        ? { x: from, y: column * step, width: to - from, height: count * step }
        : { x: column * step, y: from, width: count * step, height: to - from },
    /** Width and height of a pane that many pixels along and across. */
    pane: (along, across) => (phone ? [across, along] : [along, across]),
  };
}
