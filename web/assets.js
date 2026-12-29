// The files that are fetched while the page runs. scripts/single-file.mjs
// swaps this module for one that carries them inside the page.

export const engineModule = () => fetch(new URL("lens.wasm", import.meta.url));

/** The engine as bytes, to hand to a worker. */
export const engineBytes = async () => (await engineModule()).arrayBuffer();

export const raceWorker = () => new Worker(new URL("race-worker.js", import.meta.url), { type: "module" });
