// The Learn tab: one lesson at a time, a guess before every answer.

import { describeMatches, foundTexts, paint, rich } from "./found.js";
import { LESSONS } from "./lessons.js";

const $ = (id) => document.getElementById(id);
const PLACE = "regex-lens lesson";

/** The right option of a lesson's guess. */
export const answerOf = ({ answer, count, missing, group }) => answer ?? missing ?? group?.[1] ?? String(count);

/** A sandboxed page may not remember anything. */
function remembered() {
  try {
    return Math.max(0, Math.min(LESSONS.length - 1, Number(localStorage.getItem(PLACE)) || 0));
  } catch {
    return 0;
  }
}

function remember(index) {
  try {
    localStorage.setItem(PLACE, index);
  } catch {
    // Then it starts at the first lesson next time.
  }
}

export function setUpLearn(engine, watch) {
  let index = remembered();

  function open(next) {
    index = next;
    remember(index);
    const lesson = LESSONS[index];
    $("learn-count").textContent = `Regex 101: ${index + 1} of ${LESSONS.length}`;
    $("learn-title").textContent = lesson.title;
    rich($("learn-say"), lesson.say);
    $("learn-pattern").textContent = lesson.pattern;
    $("learn-text").textContent = lesson.text;
    rich($("learn-ask"), `Guess first. ${lesson.ask}`);
    $("learn-options").replaceChildren(...lesson.options.map((option) => optionButton(lesson, option)));
    $("learn-answer").hidden = $("learn-turn").hidden = $("learn-watch").hidden = true;
    $("learn-back").disabled = index === 0;
    $("learn-next").textContent = index === LESSONS.length - 1 ? "Try your own" : "Next";
    for (const [i, item] of [...$("learn-list").children].entries()) {
      item.firstChild.toggleAttribute("aria-current", i === index);
    }
  }

  function optionButton(lesson, option) {
    const button = document.createElement("button");
    button.type = "button";
    button.textContent = option;
    button.addEventListener("click", () => reveal(lesson, button));
    return button;
  }

  function reveal(lesson, picked) {
    const right = answerOf(lesson);
    for (const button of $("learn-options").children) {
      button.disabled = true;
      if (button.textContent === right) button.className = "right";
    }
    const good = picked.textContent === right;
    if (!good) picked.className = "wrong";
    const explained = engine.explain(lesson.pattern, "", lesson.text, 0, 1);
    paint($("learn-text"), explained);
    rich($("learn-why"), `${good ? "Yes." : `Not quite, it’s ${right}.`} ${lesson.why}`);
    $("learn-answer").hidden = false;
    $("learn-watch").hidden = !lesson.watch;
    if (lesson.goal) startTurn(lesson);
  }

  function startTurn(lesson) {
    $("learn-turn").hidden = false;
    rich($("learn-task"), lesson.task);
    $("learn-try").value = lesson.start ?? lesson.pattern;
    check();
  }

  function check() {
    const lesson = LESSONS[index];
    const pattern = $("learn-try").value;
    const text = lesson.practice ?? lesson.text;
    const explained = engine.explain(pattern, "", text, 0, 1);
    const said = $("learn-said");
    said.className = "";
    if (explained.error) {
      $("learn-practice").textContent = text;
      said.textContent = `Not finished yet: ${explained.error.message}.`;
      return;
    }
    paint($("learn-practice"), explained);
    const found = foundTexts(explained);
    const done = String(found) === String(lesson.goal);
    if (done) said.className = "done";
    const list = describeMatches(explained, 6).map(({ text }) => text).join(", ");
    const more = found.length > 6 ? ` and ${found.length - 6} more` : "";
    said.textContent = done ? "That’s it." : found.length ? `Finds ${list}${more}.` : "Finds nothing.";
  }

  $("learn-list").replaceChildren(
    ...LESSONS.map((lesson, i) => {
      const item = document.createElement("li");
      const button = document.createElement("button");
      const [sign, means] = [document.createElement("code"), document.createElement("span")];
      sign.textContent = lesson.sign;
      means.textContent = lesson.means;
      button.type = "button";
      button.append(sign, means);
      button.addEventListener("click", () => {
        open(i);
        scrollTo(0, 0);
      });
      item.append(button);
      return item;
    }),
  );
  $("learn-try").addEventListener("input", check);
  $("learn-show").addEventListener("click", () => {
    $("learn-try").value = LESSONS[index].solution;
    check();
  });
  $("learn-watch").addEventListener("click", () => watch("watch", LESSONS[index]));
  $("learn-back").addEventListener("click", () => {
    open(index - 1);
    scrollTo(0, 0);
  });
  $("learn-next").addEventListener("click", () => {
    if (index === LESSONS.length - 1) return watch("explain");
    open(index + 1);
    scrollTo(0, 0);
  });
  open(index);
}
