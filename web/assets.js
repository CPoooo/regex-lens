// The two files that are fetched while the page runs. scripts/single-file.mjs
// swaps this module for one that carries them inside the page.

export const engineModule = () => fetch(new URL("lens.wasm", import.meta.url));

export const raceWorker = () => new Worker(new URL("race-worker.js", import.meta.url));
