// Loads the engine and passes strings in and out. See crates/wasm/src/lib.rs
// for the shape of what comes back. All offsets are bytes of UTF-8.

const encoder = new TextEncoder();
const decoder = new TextDecoder();

/** @param {BufferSource | Promise<Response>} source the compiled module */
export async function load(source) {
  const bytes = source instanceof Promise ? await (await source).arrayBuffer() : source;
  const { instance } = await WebAssembly.instantiate(bytes);
  const wasm = instance.exports;

  const call = (name, strings, ...numbers) => {
    const pieces = strings.map((s) => {
      const data = typeof s === "string" ? encoder.encode(s) : s;
      const at = wasm.lens_alloc(data.length);
      new Uint8Array(wasm.memory.buffer, at, data.length).set(data);
      return [at, data.length];
    });
    const packed = BigInt.asUintN(64, wasm[name](...pieces.flat(), ...numbers));
    for (const [at, length] of pieces) wasm.lens_free(at, length);
    const at = Number(packed >> 32n);
    const length = Number(packed & 0xffffffffn);
    const json = decoder.decode(new Uint8Array(wasm.memory.buffer, at, length));
    wasm.lens_free(at, length);
    return JSON.parse(json);
  };

  return {
    /** Everything about the first search of `text` from byte `from` on. */
    explain: (pattern, flags, text, from = 0, maxSteps = 400) =>
      call("lens_explain", [pattern, flags, text], from, maxSteps),
    /** Only the matches, found the fast way. */
    search: (pattern, flags, text) => call("lens_search", [pattern, flags, text]),
  };
}
