/** `step` is where the chart opens: a moment with something to see. */
export const EXAMPLES = [
  {
    name: "Groups",
    pattern: "(\\w+)@(\\w+)\\.com",
    text: "mail ada@lovelace.com now",
    step: 16,
    lesson: "Several places in the pattern are read at once, and each keeps its own groups.",
  },
  {
    name: "Greedy",
    pattern: "<.+>",
    text: "<b>bold</b> text",
    step: 7,
    lesson: "Greedy + prefers to go on, so a match found early waits for a longer one.",
  },
  {
    name: "Lazy",
    pattern: "<.+?>",
    text: "<b>bold</b> text",
    step: 3,
    lesson: "Lazy +? prefers to stop, so the first > ends the search.",
  },
  {
    name: "Order",
    pattern: "cat|category|dog",
    text: "a category",
    step: 5,
    lesson: "The first alternative that works wins, even when a later one would match more.",
  },
  {
    name: "The trap",
    pattern: "(a+)+$",
    text: "aaaaaaaaaaaaaaaaaaaaaaaa!",
    step: 18,
    lesson: "There are millions of ways to split these a’s, but only one place to stand, so each letter takes one step.",
  },
  {
    name: "Word edge",
    pattern: "\\bcat\\b",
    text: "concat cat, cats, cat",
    step: 10,
    lesson: "\\b reads nothing. It only checks that a word starts or ends here.",
  },
  {
    name: "Any case",
    pattern: "été \\d+",
    flags: "i",
    text: "L’ÉTÉ 2027 🌻",
    step: 7,
    lesson: "With i on, é and É are the same letter, and an emoji is one symbol, not four bytes.",
  },
];
