/** The pattern as pieces, each piece with the class that marks it. */
function pieces(pattern, spans) {
  const cuts = new Map();
  let at = 0;
  // Spans count bytes of UTF-8; strings count something else.
  const letters = [...pattern].map((letter) => {
    const piece = { letter, at, kind: "" };
    at += new TextEncoder().encode(letter).length;
    return piece;
  });
  for (const { start, end, kind } of spans) {
    const inside = letters.filter((piece) => piece.at >= start && piece.at < end && !piece.kind);
    for (const piece of inside) piece.kind = kind;
    if (inside.length) cuts.set(inside[0].at, true);
  }
  const joined = [];
  for (const { letter, at, kind } of letters) {
    const last = joined.at(-1);
    if (last && last.kind === kind && !cuts.has(at)) last.text += letter;
    else joined.push({ text: letter, kind });
  }
  return joined;
}

/**
 * Marks parts of the pattern field. The field's own text is see-through; what
 * shows is this copy, right under it, letter for letter.
 */
export function markPattern(copy, field, spans) {
  const nodes = pieces(field.value, spans).map(({ text, kind }) => {
    const node = document.createElement(kind ? "mark" : "span");
    node.className = kind;
    node.textContent = text;
    return node;
  });
  const end = document.createElement("span");
  end.className = spans.some(({ kind, start, end }) => kind === "wrong" && start === end) ? "wrong gap" : "gap";
  copy.replaceChildren(...nodes, end);
  if (document.activeElement !== field) bringIntoView(copy, field);
  copy.scrollLeft = field.scrollLeft;
}

function bringIntoView(copy, field) {
  const first = copy.querySelector("mark");
  if (!first) return;
  const [left, right] = [first.offsetLeft, first.offsetLeft + first.offsetWidth];
  const edge = 24;
  if (left - edge < field.scrollLeft) field.scrollLeft = left - edge;
  else if (right + edge > field.scrollLeft + field.clientWidth) field.scrollLeft = right + edge - field.clientWidth;
}
