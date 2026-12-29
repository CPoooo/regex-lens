// Runs the browser's own RegExp away from the page, so that the page can stop
// it when it hangs. `clock` is also used by race.js, in its own copy.

/** Time of one run, from as many runs as it takes to get past a coarse clock. */
const clock = (run) => {
  for (let runs = 1; ; runs *= 4) {
    const start = performance.now();
    for (let i = 0; i < runs; i++) run();
    const spent = performance.now() - start;
    if (spent >= 25) return spent / runs;
  }
};

onmessage = ({ data: { pattern, text } }) => {
  try {
    postMessage({ ms: clock(() => new RegExp(pattern).exec(text)) });
  } catch (error) {
    postMessage({ error: error.message });
  }
};
