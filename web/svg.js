const SVG = "http://www.w3.org/2000/svg";

/** Makes an SVG element. Strings among the children become text, never markup. */
export function el(name, attributes = {}, ...children) {
  const node = document.createElementNS(SVG, name);
  for (const [key, value] of Object.entries(attributes)) node.setAttribute(key, value);
  node.append(...children);
  return node;
}

export function svg(width, height, ...children) {
  return el("svg", { width, height, viewBox: `0 0 ${width} ${height}` }, ...children);
}

/** Text centred on x, unless `anchor` says otherwise. */
export function words(x, y, size, text, { anchor = "middle", kind = "", fill } = {}) {
  const attributes = { x, y, "font-size": size, "text-anchor": anchor, class: kind };
  if (fill) attributes.style = `fill:${fill}`;
  return el("text", attributes, text);
}

/** Cuts text to `room` characters, counting whole code points. */
export function clip(text, room) {
  const letters = [...text];
  return letters.length <= room ? text : letters.slice(0, Math.max(1, room - 1)).join("") + "…";
}
