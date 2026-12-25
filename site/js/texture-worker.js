// texture-worker.js — Off-main-thread Web Worker for baking 1024×1024 packed
// procedural PBR textures (albedo+height, Nxy+roughness+AO, detail) via WASM.

let cachedWasmUrl = null;
let cachedExports = null;

async function ensureWasm(wasmUrl) {
  if (cachedExports && cachedWasmUrl === wasmUrl) return cachedExports;
  const res = await fetch(wasmUrl);
  if (!res.ok) throw new Error(`Worker failed to fetch ${wasmUrl}: HTTP ${res.status}`);
  let module = null;
  if (typeof WebAssembly.compileStreaming === "function") {
    try {
      const streamRes = typeof res.clone === "function" ? res.clone() : res;
      module = await WebAssembly.compileStreaming(Promise.resolve(streamRes));
    } catch {
      // Fall back to bytes when MIME type or streaming compile is unavailable.
    }
  }
  if (!module) {
    const bytes = await res.arrayBuffer();
    module = await WebAssembly.compile(bytes);
  }
  const instantiated = await WebAssembly.instantiate(module, {});
  const instance = instantiated?.instance ?? instantiated;
  cachedWasmUrl = wasmUrl;
  cachedExports = instance.exports;
  return cachedExports;
}

self.addEventListener("message", async (ev) => {
  const { jobId, wasmUrl, recipe, seed, size } = ev.data || {};
  try {
    const w = await ensureWasm(wasmUrl);
    if (typeof w.render_bake_procedural !== "function") {
      throw new Error("WASM module lacks render_bake_procedural export");
    }
    const detailSize = Math.min(256, Math.max(64, size >> 2));
    const status = w.render_bake_procedural(recipe | 0, seed >>> 0, size | 0, detailSize | 0);
    if (status < 0) {
      throw new Error(`render_bake_procedural failed with code ${status}`);
    }
    const baseBytes = size * size * 4;
    const detailBytes = detailSize * detailSize * 4;
    const ptr = w.render_bake_procedural_ptr();
    const mem = new Uint8Array(w.memory.buffer, ptr, baseBytes * 2 + detailBytes);
    const albedo = mem.slice(0, baseBytes).buffer;
    const surface = mem.slice(baseBytes, baseBytes * 2).buffer;
    const detail = mem.slice(baseBytes * 2, baseBytes * 2 + detailBytes).buffer;
    self.postMessage(
      { jobId, size, detailSize, albedo, surface, detail },
      [albedo, surface, detail],
    );
  } catch (err) {
    self.postMessage({ jobId, error: String(err?.message || err) });
  }
});
