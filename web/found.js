// Shows what a pattern found in a text.

import { between, groupName } from "./words.js";

/** Adds `text` to a node, with anything between backticks set as code. */
export function rich(node, text) {
  const pieces = text.split("`").map((piece, i) => {
    if (i % 2 === 0) return piece;
    const code = document.createElement("code");
    code.textContent = piece;
    return code;
  });
  node.replaceChildren(...pieces);
  return node;
}

/** Writes the text out with every match marked. */
export function paint(node, { symbols, matches }) {
  const pieces = [];
  let which = 0;
  let open = null;
  for (const { at, text } of symbols) {
    while (which < matches.length && matches[which][1] <= at) which += 1;
    const inside = which < matches.length && matches[which][0] <= at;
    const key = inside ? which : -1;
    if (open?.key !== key) {
      open = { key, node: document.createElement(inside ? "mark" : "span") };
      pieces.push(open.node);
    }
    open.node.textContent += text ?? "?";
  }
  node.replaceChildren(...pieces);
}

export const foundTexts = (explained) => explained.matches.map(([start, end]) => between(explained, start, end));

/** Lines such as `“ada@home”, group 1: “ada”`. */
export function describeMatches(explained, most) {
  return explained.matches.slice(0, most).map((slots) => {
    const groups = [];
    for (let group = 1; group * 2 < slots.length; group++) {
      const [start, end] = [slots[group * 2], slots[group * 2 + 1]];
      const kept = start === null ? "nothing" : `“${between(explained, start, end)}”`;
      groups.push(`${groupName({ group, name: explained.groups[group] })}: ${kept}`);
    }
    return { text: slots[0] === slots[1] ? "an empty spot" : `“${between(explained, slots[0], slots[1])}”`, groups };
  });
}
