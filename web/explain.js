// Puts a pattern into words, piece by piece, from the engine's own tree of it.

const MOST_ROWS = 80;

const SETS = {
  "\\d": "a digit",
  "\\D": "anything but a digit",
  "\\w": "a letter, digit or _",
  "\\W": "anything but a letter, digit or _",
  "\\s": "a space, tab or line end",
  "\\S": "anything but a space, tab or line end",
};

const PLACES = {
  TextStart: "the start of the text",
  TextEnd: "the end of the text",
  LineStart: "the start of a line",
  LineEnd: "the end of a line",
  WordBoundary: "the edge of a word",
  NotWordBoundary: "anywhere but the edge of a word",
  WordStart: "the start of a word",
  WordEnd: "the end of a word",
};

const NAMED = { " ": "a space", "\n": "a line end", "\t": "a tab", "\r": "a carriage return" };
const ESCAPES = { n: "\n", t: "\t", r: "\r" };

const quote = (text) => `“${text}”`;
const either = (words) => (words.length < 2 ? words.join("") : `${words.slice(0, -1).join(", ")} or ${words.at(-1)}`);

/** The character a set stands for, if it is one, perhaps in either case. */
function letterOf(node) {
  if (node.kind !== "set" || !node.chars) return null;
  if ([...node.chars].length === 1) return node.chars;
  return [...node.source].length === 1 ? node.source : null;
}

const anyCase = (node) => [...node.chars].length > 1;

function literal(nodes) {
  const text = nodes.map(letterOf).join("");
  const said = NAMED[text] ?? (text === "." ? "a real dot" : quote(text.replaceAll("\n", "↵").replaceAll("\t", "⇥")));
  return nodes.some(anyCase) ? `${said}, capitals or not` : said;
}

/** What is inside [...], in words, or null if it is too clever for a line. */
function members(inside) {
  const words = [];
  const letters = [...inside];
  const take = () => {
    const letter = letters.shift();
    if (letter !== "\\") return { letter };
    const next = letters.shift();
    if (SETS[`\\${next}`]) return { words: SETS[`\\${next}`] };
    if (ESCAPES[next]) return { letter: ESCAPES[next] };
    return /[a-z0-9]/i.test(next) ? null : { letter: next };
  };
  const say = (letter) => NAMED[letter] ?? (/[\p{L}\p{N}]/u.test(letter) ? letter : quote(letter));
  while (letters.length) {
    if (letters[0] === "[" || /^(&&|--|~~)/.test(letters.slice(0, 2).join(""))) return null;
    const first = take();
    if (!first) return null;
    if (first.words) words.push(first.words);
    else if (letters[0] === "-" && letters.length > 1) {
      letters.shift();
      const last = take();
      if (!last?.letter) return null;
      words.push(`${say(first.letter)} to ${say(last.letter)}`);
    } else words.push(say(first.letter));
  }
  return words;
}

function setWords(node) {
  if (letterOf(node) !== null) return literal([node]);
  const { source, newline } = node;
  if (source === ".") return newline ? "any one character" : "any one character except a line end";
  if (SETS[source]) return SETS[source];
  const [, not, inside] = source.match(/^\[(\^?)([^]*)\]$/) ?? [];
  const words = inside && members(inside);
  if (!words) return `one character from the set ${source}`;
  return not ? `any one character except ${either(words)}` : `one of these: ${either(words)}`;
}

function times({ min, max, greedy }) {
  if (max === 0) return "none of";
  if (min === 0 && max === 1) return greedy ? "maybe" : "maybe, but only if it has to";
  const count =
    max === null ? (min === 0 ? "any number of, even none" : min === 1 ? "one or more of" : `${min} or more of`)
    : min === max ? `exactly ${min} of`
    : `${min} to ${max} of`;
  return greedy || min === max ? count : `${count}, as few as it can`;
}

/** A piece in a few words, or null if it needs lines of its own. */
function phrase(node) {
  if (node.kind === "empty") return "nothing at all";
  if (node.kind === "set") return setWords(node);
  if (node.kind === "look") return `this spot must be ${PLACES[node.look]}`;
  if (node.kind === "concat") return node.items.every((item) => letterOf(item) !== null) ? literal(node.items) : null;
  if (node.kind === "alternate") {
    const words = node.items.map((item) => (item.kind === "set" || item.kind === "concat" ? phrase(item) : null));
    return words.every(Boolean) && words.length <= 6 ? either(words) : null;
  }
  if (node.kind !== "repeat") return null;
  const [item] = node.items;
  const inside = ["repeat", "group", "look"].includes(item.kind) ? null : phrase(item);
  return inside && `${times(node)}: ${inside}`;
}

/**
 * One line for each piece of the pattern, in reading order.
 * @returns {{source: string, text: string, depth: number, keeps?: string}[]}
 */
export function explainPattern({ tree, groups }) {
  const rows = [];
  const add = (node, text, depth, more = {}) => rows.push({ source: node.source, text, depth, ...more });

  function visit(node, depth) {
    if (rows.length > MOST_ROWS) return;
    if (node.kind === "concat") return inARow(node.items, depth);
    const keeps = node.kind === "group" ? (groups[node.index] ?? `group ${node.index}`) : undefined;
    const short = phrase(keeps ? node.items[0] : node);
    if (short) return add(node, short, depth, { keeps });
    if (keeps) add(node, "all of this, in order:", depth, { keeps });
    else if (node.kind === "repeat") add(node, `${times(node)}: all of this, in order:`, depth);
    else add(node, "any one of these, trying the first one first:", depth);
    for (const item of node.items) {
      const choice = node.kind === "alternate" && item.kind === "concat" && !phrase(item);
      if (choice) add(item, "all of this, in order:", depth + 1);
      visit(item, depth + (choice ? 2 : 1));
    }
  }

  /** Plain letters next to each other read as one word. */
  function inARow(items, depth) {
    let word = [];
    const finish = () => {
      if (word.length) add({ source: word.map(({ source }) => source).join("") }, literal(word), depth);
      word = [];
    };
    for (const item of items) {
      if (letterOf(item) !== null) word.push(item);
      else {
        finish();
        visit(item, depth);
      }
    }
    finish();
  }

  visit(tree, 0);
  if (rows.length > MOST_ROWS) {
    rows.length = MOST_ROWS;
    rows.push({ source: "…", text: "and so on. This one is too long to spell out here.", depth: 0 });
  }
  return rows;
}

/** The same search in TypeScript, or null where its regexes can't say it. */
export function inTypeScript(pattern, flags) {
  if (!pattern || flags.includes("U") || pattern.includes("\n")) return null;
  const body = pattern.replace(/\\[^]|\//g, (piece) => (piece === "/" ? "\\/" : piece));
  // These mean something else there, without an error.
  if (/\\[AzZ<>]|\[\[|&&|\\b\{/.test(pattern)) return null;
  try {
    new RegExp(body, flags);
  } catch {
    return null;
  }
  return `text.matchAll(/${body}/g${flags})`;
}
