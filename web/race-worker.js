// Runs one engine away from the page, so that the page can stop it if it hangs.
//
// First comes `{ module }`, the bytes of regex-lens, for its worker only. Then
// questions `{ pattern, text }`, each answered with `{ ms }` or `{ error }`.

import { load } from "./engine.js";

/** Time of one run, from as many runs as it takes to get past a coarse clock. */
function clock(run) {
  for (let runs = 1; ; runs *= 4) {
    const start = performance.now();
    for (let i = 0; i < runs; i++) run();
    const spent = performance.now() - start;
    if (spent >= 25) return spent / runs;
  }
}

let search = ({ pattern, text }) => new RegExp(pattern).exec(text);

onmessage = async ({ data }) => {
  if (data.module) {
    const engine = await load(data.module);
    search = ({ pattern, text }) => {
      const { error } = engine.search(pattern, "", text);
      if (error) throw new Error(error.message);
    };
    return postMessage({ ready: true });
  }
  try {
    postMessage({ ms: clock(() => search(data)) });
  } catch (error) {
    postMessage({ error: error.message });
  }
};
