// Packs the page into target/regex-lens.html: one file that needs no network.
//
// Each module becomes a function that returns its exports, and the engine, the
// fonts and the race's worker travel inside as text. Run it after build-web.sh.

import { mkdirSync, readFileSync, writeFileSync } from "node:fs";

const root = new URL("..", import.meta.url);
const read = (path) => readFileSync(new URL(`web/${path}`, root), "utf8");
const base64 = (path) => readFileSync(new URL(`web/${path}`, root)).toString("base64");
/** Text that is safe inside a script element. */
const quoted = (text) => JSON.stringify(text).replaceAll("<", "\\u003c");

const IMPORT = /^import (\{[^}]*\}) from "\.\/([^"]+)";$/gm;
const EXPORT = /^export (?:async )?(?:const|function|class) (\w+)/gm;
const nameOf = (path) => `module_${path.replace(/\W/g, "_")}`;

/** The module and everything it imports, in the order they have to run. */
function bundle(path, done = new Map()) {
  if (done.has(path)) return done;
  const code = path === "assets.js" ? assets() : read(path);
  for (const [, , from] of code.matchAll(IMPORT)) bundle(from, done);
  const names = [...code.matchAll(EXPORT)].map(([, name]) => name);
  const body = code
    .replace(IMPORT, (_, wanted, from) => `const ${wanted} = ${nameOf(from)};`)
    .replace(/^export /gm, "");
  if (/^\s*(import|export)\b/m.test(body)) throw new Error(`${path} has an import or export this script can't read`);
  done.set(path, `const ${nameOf(path)} = (() => {\n${body}\nreturn { ${names.join(", ")} };\n})();`);
  return done;
}

/** Takes the place of web/assets.js. */
const assets = () => `
export const engineModule = () => Uint8Array.from(atob(${quoted(base64("lens.wasm"))}), (c) => c.charCodeAt(0));
export const engineBytes = async () => engineModule();
export const raceWorker = () => {
  const code = new Blob([${quoted([...bundle("race-worker.js").values()].join("\n"))}], { type: "text/javascript" });
  return new Worker(URL.createObjectURL(code));
};
`;

const css = read("page.css").replace(/url\((fonts\/[^)]+)\)/g, (_, path) => `url(data:font/woff2;base64,${base64(path)})`);
const script = [...bundle("main.js").values()].join("\n").replaceAll("</script", "<\\/script");
const page = read("index.html")
  .replace('<link rel="stylesheet" href="page.css">', () => `<style>\n${css}</style>`)
  .replace('<script type="module" src="main.js"></script>', () => `<script type="module">\n${script}\n</script>`);
if (/(?:src|href)="(?!data:)/.test(page.replace(/<script[^]*<\/script>/, ""))) throw new Error("something is still a separate file");

mkdirSync(new URL("target", root), { recursive: true });
writeFileSync(new URL("target/regex-lens.html", root), page);
console.log(`target/regex-lens.html: ${Math.round(page.length / 1024)} KB`);
