// Turns what the engine reported into what the chart draws: which lane each
// thread is on and which thread it came from. Nothing here decides a match.

/** States that take up a lane. The others are passed through for free. */
const hasLane = (state) => ["set", "any", "look", "match"].includes(state.op);

/**
 * @param explained what `engine.explain` returned
 * @returns lanes, the links between them, the letters, and one entry per step
 */
export function readRun(explained) {
  const { states, symbols, nfa, dfa } = explained;
  const anyId = states.findIndex((state) => state.op === "any");
  const numbered = states.map((state, id) => ({ id, ...state }));
  const lanes = [numbered[anyId], ...numbered.filter((state) => state.id !== anyId && hasLane(state))];
  const laneOf = new Map(lanes.map((lane, i) => [lane.id, i]));
  const columnAt = new Map(symbols.map((symbol, i) => [symbol.at, i]));

  const steps = [];
  for (const [i, raw] of nfa.steps.entries()) {
    const before = steps.at(-1);
    const { parents, checks, joins } = follow(explained, before, raw.visited);
    const move = dfa.steps[i]?.at === raw.at ? dfa.steps[i] : null;
    const threads = raw.threads.map((thread, rank) => ({
      state: thread.state,
      lane: laneOf.get(thread.state),
      slots: thread.slots,
      from: parents.get(thread.state) ?? null,
      fate: fateOf(raw, rank),
      wins: false,
    }));
    steps.push({
      at: raw.at,
      column: columnAt.get(raw.at) ?? symbols.length,
      symbol: raw.len ? symbols[columnAt.get(raw.at)] : null,
      threads,
      matched: raw.matched,
      checks: checks.map((check) => ({ ...check, lane: laneOf.get(check.state) })),
      joins: joins.map((join) => ({ ...join, lane: laneOf.get(join.state) })),
      canStartLater: Boolean(move && dfa.states[move.from].nfa.includes(anyId)),
      move,
    });
  }
  if (nfa.result) markWinner(steps);

  return {
    lanes,
    laneOf,
    links: links(states, lanes, laneOf),
    symbols,
    steps,
    boxes: dfa.states,
    needsBefore: hasTwins(dfa.states),
    groups: explained.groups,
    result: nfa.result,
    truncated: nfa.truncated,
    hasChecks: lanes.some((lane) => lane.op === "look"),
  };
}

/** Whether two boxes hold the same places and differ only in what came before. */
const hasTwins = (boxes) => new Set(boxes.map(({ nfa }) => String(nfa))).size < boxes.length;

function fateOf(step, rank) {
  if (step.matched === rank) return "matched";
  if (step.matched !== null && rank > step.matched) return "dropped";
  return step.advanced.includes(rank) ? "on" : "refused";
}

/**
 * Finds which earlier thread each state was reached from.
 *
 * The engine lists the states of a step in the order it reached them. Walking
 * the free moves in the same order shows who got there first. A check whose
 * next state is missing from the list said no.
 *
 * `from` is a rank in the step before, or null for a try that starts here.
 */
function follow({ states, start }, before, visited) {
  const parents = new Map();
  const checks = [];
  const joins = [];
  const survivors = before?.threads.flatMap((thread, rank) =>
    thread.fate === "on" ? [{ id: states[thread.state].next[0], from: rank, via: [] }] : [],
  );
  const pending = [...(survivors ?? []), { id: start, from: null, via: [] }].reverse();
  const seen = new Set();
  let reached = 0;
  while (pending.length) {
    const { id, from, via, check } = pending.pop();
    if (seen.has(id)) {
      if (hasLane(states[id])) joins.push({ state: id, from });
      continue;
    }
    if (visited[reached] !== id) {
      if (check) check.passed = false;
      continue;
    }
    reached += 1;
    seen.add(id);
    if (check) check.passed = true;
    const { op, next } = states[id];
    if (op === "look") {
      const asked = { state: id, from, via, passed: null };
      checks.push(asked);
      pending.push({ id: next[0], from, via: [...via, id], check: asked });
    } else if (hasLane(states[id])) {
      parents.set(id, { from, via });
    } else {
      for (const to of next.toReversed()) pending.push({ id: to, from, via });
    }
  }
  return { parents, checks, joins: joins.filter(({ from }) => isLost(from, parents)) };
}

/** Whether a thread went on but every place it could go was already taken. */
function isLost(rank, parents) {
  return rank !== null && ![...parents.values()].some((parent) => parent.from === rank);
}

function markWinner(steps) {
  let at = steps.findLastIndex((step) => step.matched !== null);
  let rank = steps[at].matched;
  while (rank !== null && at >= 0) {
    const thread = steps[at].threads[rank];
    thread.wins = true;
    rank = thread.from?.from ?? null;
    at -= 1;
  }
}

/** Where each lane leads: pairs of lanes, in order of preference. */
function links(states, lanes, laneOf) {
  return lanes.flatMap((lane, from) =>
    lane.next.length ? reachable(states, lane.next[0]).map((id) => ({ from, to: laneOf.get(id) })) : [],
  );
}

function reachable(states, first) {
  const found = [];
  const seen = new Set();
  const pending = [first];
  while (pending.length) {
    const id = pending.pop();
    if (seen.has(id)) continue;
    seen.add(id);
    if (hasLane(states[id])) found.push(id);
    else pending.push(...states[id].next.toReversed());
  }
  return found;
}

/** The thread whose groups are shown: the one that will win, or else the first. */
function leader(step) {
  return step.threads.find((thread) => thread.wins) ?? step.threads[0] ?? null;
}

/** The slots to show at a step: the leader's, and at the end the match itself. */
export function shownSlots(run, step) {
  if (step === run.steps.at(-1) && !run.truncated) return run.result ?? [];
  return leader(step)?.slots ?? [];
}

/** What each group holds by then: `{ group, name, start, end, open }`. */
export function heldGroups(run, step) {
  const slots = shownSlots(run, step);
  const held = [];
  for (let group = 1; group * 2 < slots.length; group++) {
    const [start, end] = [slots[group * 2], slots[group * 2 + 1]];
    if (start === null) continue;
    // A repeated group that has started again still has its old end.
    const open = end === null || end < start;
    if (open && start === step.at) continue;
    held.push({ group, name: run.groups[group], start, end: open ? step.at : end, open });
  }
  return held;
}
