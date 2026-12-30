// Drives the page in a real browser at both sizes. Run: node web/tests/page.mjs
//
// CHROME      the browser (default: the one Playwright installed)
// PLAYWRIGHT  where to import playwright-core from, if it isn't installed here

import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFile } from "node:fs/promises";
import { createServer } from "node:http";
import { extname } from "node:path";
import { fileURLToPath } from "node:url";
import { load } from "../engine.js";
import { explainPattern, inTypeScript } from "../explain.js";
import { LESSONS } from "../lessons.js";
import { between } from "../words.js";
import { CASES } from "./cases.mjs";

const { chromium } = await import(process.env.PLAYWRIGHT ?? "playwright-core");
const web = new URL("../", import.meta.url);
const engine = await load(await readFile(new URL("lens.wasm", web)));

const TYPES = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".wasm": "application/wasm", ".woff2": "font/woff2" };
const SIZES = [
  { name: "desktop", viewport: { width: 1440, height: 900 } },
  { name: "phone", viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true },
];

const server = createServer(async (request, response) => {
  const path = new URL(request.url, "http://localhost").pathname;
  try {
    const body = await readFile(new URL(`.${path === "/" ? "/index.html" : path}`, web));
    response.writeHead(200, { "content-type": TYPES[extname(path)] ?? "text/html" }).end(body);
  } catch {
    response.writeHead(404).end();
  }
});
await new Promise((ready) => server.listen(0, "127.0.0.1", ready));
const address = `http://127.0.0.1:${server.address().port}/`;
const browser = await chromium.launch({ executablePath: process.env.CHROME, args: ["--no-sandbox"] });

let checks = 0;
const problems = [];
async function check(name, body) {
  checks += 1;
  try {
    await body();
  } catch (error) {
    problems.push(name);
    console.log(`FAILED ${name}\n  ${error.message.replaceAll("\n", "\n  ")}`);
  }
}

/** What a pattern finds, and what its groups hold, as text. */
function finds(pattern, text) {
  const explained = engine.explain(pattern, "", text);
  assert.ok(!explained.error, pattern);
  return explained.matches.map((slots) => {
    const parts = [];
    for (let i = 0; i < slots.length; i += 2) parts.push(between(explained, slots[i], slots[i + 1]));
    return parts;
  });
}

for (const lesson of LESSONS) {
  await check(`lesson "${lesson.title}" is true`, () => {
    const { pattern, text, count, missing, group, options, goal, solution } = lesson;
    const found = finds(pattern, text);
    const whole = found.map(([first]) => first);
    if (count !== undefined) assert.ok(found.length === count && options.includes(String(count)));
    if (missing) assert.deepEqual(options.filter((option) => !whole.includes(option)), [missing]);
    if (group) assert.ok(found[0][group[0]] === group[1] && options.includes(group[1]));
    if (!goal) return;
    const practice = lesson.practice ?? text;
    assert.deepEqual(finds(solution, practice).map(([first]) => first), goal);
    assert.notDeepEqual(finds(lesson.start ?? pattern, practice).map(([first]) => first), goal, "nothing left to do");
  });
}

const SAID = [
  ["(\\w+)@(\\w+)\\.com", "one or more of: a letter, digit or _ [group 1] / “@” / one or more of: a letter, digit or _ [group 2] / “.com”"],
  ["3\\.5?", "“3.” / maybe: “5”"],
  ["\\.", "a real dot"],
  ["colou*r", "“colo” / any number of, even none: “u” / “r”"],
  ["[^,\\n]+?x{2}y{2,}z{1,3}", "one or more of, as few as it can: any one character except “,” or a line end / exactly 2 of: “x” / 2 or more of: “y” / 1 to 3 of: “z”"],
  ["[a-z0-9._-]", "one of these: a to z, 0 to 9, “.”, “_” or “-”"],
  ["[\\w-]\\s", "one of these: a letter, digit or _ or “-” / a space, tab or line end"],
  ["[a&&b]", "one character from the set [a&&b]"],
  ["cat|dog", "“cat” or “dog”"],
  ["cat|dog|", "any one of these, trying the first one first: /  “cat” /  “dog” /  nothing at all"],
  ["(a+)+$", "one or more of: all of this, in order: /  one or more of: “a” [group 1] / this spot must be the end of the text"],
  ["(?m)^a|b.", "any one of these, trying the first one first: /  all of this, in order: /   this spot must be the start of a line /   “a” /  all of this, in order: /   “b” /   any one character except a line end"],
  ["(?<year>\\d{4})", "exactly 4 of: a digit [year]"],
  ["(?i)été", "“été”, capitals or not"],
];
for (const [pattern, wanted] of SAID) {
  await check(`/${pattern}/ in words`, () => {
    const rows = explainPattern(engine.explain(pattern, "", ""));
    const said = rows.map(({ text, depth, keeps }) => " ".repeat(depth) + text + (keeps ? ` [${keeps}]` : "")).join(" / ");
    assert.equal(said, wanted);
  });
}
await check("TypeScript only where it means the same", () => {
  assert.equal(inTypeScript("a/b\\/", "i"), "text.matchAll(/a\\/b\\//gi)");
  for (const [pattern, flags] of [["a", "U"], ["\\Aa", ""], ["(?i)a", "x"], ["[a&&b]", ""]]) assert.equal(inTypeScript(pattern, flags), null, pattern);
});

/** Opens a page that remembers everything it complained about. */
async function open(size, url = address, script = () => {}, tab = "watch") {
  const context = await browser.newContext(size);
  await context.addInitScript(script);
  const page = await context.newPage();
  page.complaints = [];
  page.on("console", (message) => message.type() === "error" && page.complaints.push(message.text()));
  page.on("pageerror", (error) => page.complaints.push(error.stack));
  await page.goto(url);
  await page.waitForSelector("body.ready");
  if (tab !== "learn") await page.click(`[data-view="${tab}"]`);
  return page;
}

async function isTidy(page) {
  const [scroll, client] = await page.evaluate(() => {
    const { scrollWidth, clientWidth } = document.documentElement;
    return [scrollWidth, clientWidth];
  });
  assert.ok(scroll <= client, `the page is ${scroll} wide in a window of ${client}`);
  assert.deepEqual(page.complaints, []);
}

const type = (page, pattern, text, flags = "") =>
  page.evaluate(
    ([pattern, text, flags]) => {
      for (const button of document.querySelectorAll("[data-flag]")) button.setAttribute("aria-pressed", flags.includes(button.dataset.flag));
      document.getElementById("pattern").value = pattern;
      document.getElementById("text").value = text;
      document.getElementById("text").dispatchEvent(new Event("input"));
    },
    [pattern, text, flags],
  );

/** Goes from the first step to the last with the keyboard. Returns how many there were. */
async function walk(page) {
  await page.evaluate(() => document.activeElement.blur());
  await page.keyboard.press("Home");
  return page.evaluate(() => {
    const said = document.getElementById("explanation");
    let steps = 1;
    while (!document.getElementById("on").disabled) {
      document.getElementById("on").click();
      if (!said.textContent || /undefined|null|NaN/.test(said.textContent)) throw new Error(`said "${said.textContent}"`);
      steps += 1;
    }
    return steps;
  });
}

const highlighted = (page) => page.evaluate(() => document.querySelector("[data-match]")?.dataset.match ?? null);

async function checkCase(page, [pattern, text, flags = "", mistake]) {
  await type(page, pattern, text, flags);
  const { error } = engine.explain(pattern, flags, text);
  const { matches } = engine.search(pattern, flags, text);
  assert.equal(Boolean(error), Boolean(mistake), "the case is not what it says it is");
  if (error) {
    const shown = await page.textContent("#error:not([hidden])");
    assert.equal(shown.toLowerCase(), `${error.message}.`.toLowerCase());
    assert.equal(await page.locator("#marks .wrong").count(), 1);
    return isTidy(page);
  }
  for (const [which, match] of [...matches.slice(0, 3).entries()]) {
    if (which > 0) await page.click("#next-match");
    const { nfa } = engine.explain(pattern, flags, text, which && matches[which - 1][1], 400);
    if (!nfa.truncated) assert.equal(await highlighted(page), String(match), `match ${which + 1}`);
  }
  if (!matches.length) assert.equal(await highlighted(page), null);
  const steps = await walk(page);
  assert.ok(steps >= 1);
  assert.equal(await page.locator("svg script, svg img, #chart img, #explanation *").count(), 0, "typed text became markup");
  await isTidy(page);
}

/** The Explain tab says something about every piece, and marks every match. */
async function checkWords(page, [pattern, text, flags = "", mistake]) {
  await type(page, pattern, text, flags);
  if (mistake) return isTidy(page);
  const { matches } = engine.search(pattern, flags, text);
  const rows = await page.locator("#says li").allInnerTexts();
  assert.ok(rows.length);
  const all = [...rows, await page.innerText("#found")].join("\n");
  assert.doesNotMatch(all, /undefined|null|NaN|\[object/);
  assert.equal(await page.textContent("#found-text"), text);
  assert.equal(await page.locator("#found-text mark").count(), matches.filter(([start, end]) => end > start).length);
  assert.equal(await page.locator("#says img, #found-text img, #found img").count(), 0, "typed text became markup");
  await isTidy(page);
}

for (const size of SIZES) {
  const page = await open(size);
  const on = (name, body) => check(`${size.name}: ${name}`, body);

  await on("opens", () => isTidy(page));

  const examples = await page.locator("#examples button").count();
  for (let i = 0; i < examples; i++) {
    const button = page.locator("#examples button").nth(i);
    await on(`example ${await button.textContent()}`, async () => {
      await button.click();
      assert.ok(await page.locator("#chart .body path").count() > 1);
      assert.ok(await page.textContent("#lesson"));
      assert.ok(await walk(page) > 3);
      await isTidy(page);
    });
  }

  for (const [i, one] of CASES.entries()) {
    await on(`case ${i + 1}: /${one[0]}/ on ${JSON.stringify(one[1].slice(0, 30))}`, () => checkCase(page, one));
  }

  await on("a mistake keeps the last good chart, greyed", async () => {
    await type(page, "a+", "aab");
    const before = await page.textContent("#chart .lanes");
    await type(page, "a+(", "aab");
    assert.equal(await page.textContent("#chart .lanes"), before);
    assert.ok(await page.locator("body.stale").count());
    await type(page, "a+", "aab");
    assert.equal(await page.locator("body.stale").count(), 0);
  });

  await on("plays, pauses and scrubs", async () => {
    await page.locator("#examples button").first().click();
    const step = () => page.getAttribute("#chart .text", "aria-valuenow").then(Number);
    await page.evaluate(() => document.activeElement.blur());
    await page.keyboard.press("Home");
    await page.keyboard.press(" ");
    await page.waitForFunction(() => document.querySelector("#chart .text").getAttribute("aria-valuenow") >= 3);
    await page.keyboard.press(" ");
    const paused = await step();
    await page.waitForTimeout(600);
    assert.equal(await step(), paused);
    await page.keyboard.press("ArrowRight");
    assert.equal(await step(), paused + 1);
    await page.keyboard.press("Home");
    const body = await page.locator("#chart .body").boundingBox();
    const [x, y] = size.name === "phone" ? [body.x + 30, body.y + 28 * 2.5] : [body.x + 40 * 2.5, body.y + 30];
    if (size.hasTouch) await page.touchscreen.tap(x, y);
    else await page.mouse.click(x, y);
    assert.equal(await step(), 3);
  });

  await on("keeps the pattern in the address", async () => {
    await type(page, "é(b|c)#&", "x é%20 &t=1", "im");
    await page.waitForTimeout(350);
    const again = await open(size, page.url());
    assert.equal(await again.inputValue("#pattern"), "é(b|c)#&");
    assert.equal(await again.inputValue("#text"), "x é%20 &t=1");
    assert.equal(await again.locator('[data-flag][aria-pressed="true"]').count(), 2);
    await again.context().close();
  });

  await on("lessons can be guessed, tried and turned", async () => {
    const page = await open(size, address, undefined, "learn");
    for (const [i, lesson] of LESSONS.entries()) {
      assert.equal(await page.textContent("#learn-title"), lesson.title);
      assert.ok(await page.isHidden("#learn-answer"));
      await page.locator("#learn-options button").first().click();
      assert.equal(await page.locator("#learn-options .right").count(), 1);
      assert.ok(await page.locator("#learn-text mark").count());
      if (lesson.goal) {
        await page.fill("#learn-try", "(");
        assert.match(await page.textContent("#learn-said"), /Not finished yet/);
        await page.fill("#learn-try", lesson.solution);
        assert.equal(await page.textContent("#learn-said"), "That’s it.");
      }
      await isTidy(page);
      if (i < LESSONS.length - 1) await page.click("#learn-next");
    }
    await page.reload();
    assert.equal(await page.textContent("#learn-title"), LESSONS.at(-1).title, "it forgot the lesson");
    await page.locator("#learn-options button").first().click();
    await page.click("#learn-watch");
    assert.equal(await page.inputValue("#pattern"), LESSONS.at(-1).pattern);
    assert.ok(await page.isVisible("#chart"));
    await page.context().close();
  });

  await page.click('[data-view="explain"]');
  for (const [i, one] of CASES.entries()) {
    await on(`case ${i + 1} in words`, () => checkWords(page, one));
  }
  await page.click('[data-view="watch"]');

  if (size.name === "phone") {
    await on("has room for thumbs", async () => {
      const small = [];
      for (const tab of ["learn", "explain", "watch"]) {
        await page.click(`[data-view="${tab}"]`);
        small.push(...await page.evaluate(() =>
        [...document.querySelectorAll("button, input, textarea")]
          .filter((node) => node.offsetParent && node.getBoundingClientRect().height < 44)
          .map((node) => node.outerHTML),
        ));
      }
      assert.deepEqual(small, []);
      const tiny = await page.evaluate(() =>
        [...document.querySelectorAll("input, textarea")].filter((node) => parseFloat(getComputedStyle(node).fontSize) < 16).length,
      );
      assert.equal(tiny, 0, "iOS zooms in on fields under 16px");
    });
  }
  await page.context().close();
}

/** Runs the race and returns what it said. */
async function race(page) {
  assert.match(await page.textContent("#race-result"), /Nothing has been measured/);
  await page.click("#race button");
  await page.waitForFunction(() => /1,000,000/.test(document.getElementById("race-result").textContent), null, { timeout: 60_000 });
  const said = await page.innerText("#race-result");
  assert.match(said, /your own device/);
  await isTidy(page);
  return said;
}

await check("the race finishes", async () => {
  const page = await open(SIZES[0]);
  const said = await race(page);
  assert.match(said, /RegExp (was still going after 5 s|didn’t hang)/);
  console.log(said);
  await page.context().close();
});

await check("the race says so when the browser doesn’t hang", async () => {
  const page = await open(SIZES[1], address, () => {
    window.Worker = class {
      postMessage({ module }) {
        setTimeout(() => this.onmessage({ data: module ? { ready: true } : { ms: 0.004 } }));
      }
      terminate() {}
    };
  });
  assert.match(await race(page), /RegExp didn’t hang: under 0.01 ms/);
  await page.context().close();
});

await check("the race says so when workers are blocked", async () => {
  const page = await open(SIZES[0], address, () => {
    window.Worker = class {
      constructor() {
        throw new Error("blocked");
      }
    };
  });
  await page.click("#race button");
  await page.waitForFunction(() => /may not start a background worker/.test(document.getElementById("race-result").textContent));
  await page.context().close();
});

await check("the race stops this engine too, and the page stays usable", async () => {
  const page = await open(SIZES[0]);
  await page.fill("#race [name=pattern]", "(a{0,100}){0,100}b");
  await page.click("#race button");
  await page.waitForTimeout(500);
  const started = Date.now();
  await page.click("#on");
  assert.ok(Date.now() - started < 500);
  await page.waitForFunction(() => /your own device/.test(document.getElementById("race-result").textContent), null, { timeout: 60_000 });
  console.log(await page.innerText("#race-result"));
  await page.context().close();
});

await check("large patterns can't freeze the page", async () => {
  const page = await open(SIZES[0]);
  await page.fill("#text", "aaaa");
  for (const [pattern, refused] of [["(?:a?){400}", false], ["(a?){150}", false], ["(?:a?){1000}", true]]) {
    const started = Date.now();
    await page.fill("#pattern", pattern);
    assert.equal(await page.isVisible("#error"), refused, pattern);
    const spent = Date.now() - started;
    assert.ok(spent < 1500, `${pattern} took ${spent} ms`);
  }
  await page.context().close();
});

await check("nothing spills over between phone and desktop", async () => {
  for (const width of [701, 768, 820, 1024]) {
    const page = await open({ viewport: { width, height: 1000 } });
    await isTidy(page);
    await page.context().close();
  }
});

await check("the single file works on its own", async () => {
  execFileSync("node", [fileURLToPath(new URL("../scripts/single-file.mjs", web))]);
  const file = new URL("../target/regex-lens.html", web);
  assert.ok((await readFile(file)).length < 1_000_000);
  const page = await open(SIZES[1], file.href);
  await checkCase(page, CASES[5]);
  await race(page);
  await page.context().close();
});

await check("the single file works in a sandbox that allows only scripts", async () => {
  const context = await browser.newContext(SIZES[0]);
  const page = await context.newPage();
  const complaints = [];
  page.on("pageerror", (error) => complaints.push(error.stack));
  const html = await readFile(new URL("../target/regex-lens.html", web), "utf8");
  await page.setContent('<iframe sandbox="allow-scripts" style="width:100%;height:850px"></iframe>');
  await page.evaluate((html) => (document.querySelector("iframe").srcdoc = html), html);
  const frame = page.frameLocator("iframe");
  await frame.locator("body.ready").waitFor();
  await frame.locator("#learn-options button").first().click();
  await frame.locator('[data-view="watch"]').click();
  await frame.locator("#examples button").first().click();
  await frame.locator("#on").click();
  await page.waitForTimeout(400);
  assert.deepEqual(complaints, []);
  await context.close();
});

await browser.close();
server.close();
console.log(`${checks - problems.length} of ${checks} checks passed`);
process.exitCode = problems.length ? 1 : 0;
