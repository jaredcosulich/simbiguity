// early-start.js — tiny dependency-free `<head>` module that begins streaming
// `.wasm` compilation, executor modulepreloads, and WebGL2 shader fetches the
// moment the HTML arrives, before the demo's full JS module graph finishes.

// Keep this module strictly dependency-free so it executes on the first keep-alive
// RTT without waiting on a second module fetch.
const SIMD_PROBE = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, 0x01, 0x05, 0x01, 0x60, 0x00, 0x01, 0x7b,
  0x03, 0x02, 0x01, 0x00, 0x0a, 0x16, 0x01, 0x14, 0x00, 0xfd, 0x0c,
  0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x0b,
]);
let cachedSimd;
const earlyModules = new Map();
const earlyTexts = new Map();

function normalizeUrl(url, base) {
  const resolvedBase = base ?? globalThis.location?.href ?? import.meta.url;
  try {
    return new URL(url, resolvedBase).href;
  } catch {
    return String(url);
  }
}

function parseOverride(search) {
  if (typeof search !== "string" || search.length === 0) return "auto";
  const params = new URLSearchParams(search.startsWith("?") ? search : `?${search}`);
  const renderer = (params.get("renderer") ?? "").trim().toLowerCase();
  if (renderer === "webgl2" || renderer === "webgl") return "webgl2";
  if (renderer === "webgpu") return "webgpu";
  const webgpu = (params.get("webgpu") ?? "").trim().toLowerCase();
  if (webgpu === "0" || webgpu === "false" || webgpu === "off") return "webgl2";
  if (webgpu === "1" || webgpu === "true" || webgpu === "on") return "webgpu";
  return "auto";
}

function isEarlyDisabled(search) {
  if (typeof search !== "string" || search.length === 0) return false;
  const params = new URLSearchParams(search.startsWith("?") ? search : `?${search}`);
  const flag = (params.get("early") ?? "").trim().toLowerCase();
  return flag === "0" || flag === "false" || flag === "off";
}

/**
 * Pure startup planner: given a parsed `simbiguity-early` manifest and
 * environment `{ simd, gpu, search }`, returns the exact list of WASM
 * compilations, executor modulepreloads, and shader fetches to start.
 * @param {object | null | undefined} manifest
 * @param {{ simd?: boolean, gpu?: boolean, search?: string }} [env]
 */
export function earlyStartPlan(manifest, env = {}) {
  const search = typeof env.search === "string" ? env.search : "";
  if (!manifest || typeof manifest !== "object" || isEarlyDisabled(search)) {
    return { enabled: false, executor: null, wasm: [], modulepreloads: [], shaders: [] };
  }

  const useSimd = Boolean(env.simd);
  const hasGpu = Boolean(env.gpu);
  const override = parseOverride(search);

  let executor = null;
  if (manifest.executor === "webgl2") {
    executor = "webgl2";
  } else if (manifest.executor === "auto") {
    if (override === "webgl2") executor = "webgl2";
    else if (override === "webgpu") executor = "webgpu";
    else executor = hasGpu ? "webgpu" : "webgl2";
  }

  const seenWasm = new Set();
  const wasm = [];
  for (const rawUrl of Array.isArray(manifest.wasm) ? manifest.wasm : []) {
    if (typeof rawUrl !== "string" || rawUrl.length === 0 || seenWasm.has(rawUrl)) continue;
    seenWasm.add(rawUrl);
    const m = useSimd ? rawUrl.match(/^([^?#]*?)(\.wasm)([?#].*)?$/) : null;
    const preferred = m && !m[1].endsWith(".simd")
      ? `${m[1]}.simd.wasm${m[3] ?? ""}`
      : rawUrl;
    wasm.push({
      key: rawUrl,
      url: preferred,
      fallback: preferred !== rawUrl ? rawUrl : null,
    });
  }

  const graphs = manifest.graphs && typeof manifest.graphs === "object" ? manifest.graphs : {};
  const rawPreloads =
    executor === "webgpu"
      ? graphs.webgpu
      : executor === "webgl2"
        ? graphs.webgl2
        : [];
  const modulepreloads = [...new Set(
    (Array.isArray(rawPreloads) ? rawPreloads : []).filter((u) => typeof u === "string" && u.length > 0),
  )];

  const shaders =
    executor === "webgl2"
      ? [...new Set(
          (Array.isArray(manifest.shaders) ? manifest.shaders : []).filter(
            (n) => typeof n === "string" && n.length > 0,
          ),
        )]
      : [];

  return { enabled: true, executor, wasm, modulepreloads, shaders };
}

const SOFTWARE_ADAPTER_RE = /swiftshader|llvmpipe|software|warp|subzero/i;

function isHardwareWebGpuAdapter(adapter) {
  if (!adapter) return false;
  const info = adapter.info ?? null;
  if (info?.isFallbackAdapter) return false;
  const text = [info?.vendor, info?.architecture, info?.device, info?.description]
    .filter(Boolean)
    .join(" ");
  return !SOFTWARE_ADAPTER_RE.test(text);
}

async function compileSingleUrl(url, { fetchImpl, compileStreaming, compileBytes }) {
  const res = await fetchImpl(url, { priority: "high" });
  if (!res || !res.ok) {
    throw new Error(`could not fetch ${url}: HTTP ${res?.status ?? 0}`);
  }
  if (typeof compileStreaming === "function") {
    try {
      const streamRes = typeof res.clone === "function" ? res.clone() : res;
      return await compileStreaming(Promise.resolve(streamRes));
    } catch {
      // Fall back to compiling from bytes (e.g. missing application/wasm MIME).
    }
  }
  const bytes = await res.arrayBuffer();
  return await compileBytes(bytes);
}

/** Starts streaming compilation for one planned WASM entry, falling back to scalar on error. */
export async function compileEarlyWasm(entry, deps = {}) {
  const fetchImpl = deps.fetch ?? globalThis.fetch;
  const compileStreaming = deps.compileStreaming !== undefined
    ? deps.compileStreaming
    : typeof WebAssembly === "object" && typeof WebAssembly.compileStreaming === "function"
      ? (p) => WebAssembly.compileStreaming(p)
      : null;
  const compileBytes = deps.compileBytes ?? ((bytes) => WebAssembly.compile(bytes));
  try {
    return await compileSingleUrl(entry.url, { fetchImpl, compileStreaming, compileBytes });
  } catch (err) {
    if (entry.fallback && entry.fallback !== entry.url) {
      return await compileSingleUrl(entry.fallback, { fetchImpl, compileStreaming, compileBytes });
    }
    throw err;
  }
}

/** Takes and removes the pre-started `WebAssembly.Module` promise for `url`, or `null`. */
export function takeEarlyModule(url, base) {
  const key = normalizeUrl(url, base);
  const promise = earlyModules.get(key) ?? null;
  if (promise !== null) earlyModules.delete(key);
  return promise;
}

/** Takes and removes the pre-started text fetch promise for `url`, or `null`. */
export function takeEarlyText(url, base) {
  const key = normalizeUrl(url, base);
  const promise = earlyTexts.get(key) ?? null;
  if (promise !== null) earlyTexts.delete(key);
  return promise;
}

/** Registers an early module promise (used by startup and unit tests). */
export function setEarlyModule(url, promise, base) {
  const key = normalizeUrl(url, base);
  // Prevent unhandledrejection warnings if the page navigates away or never consumes it.
  Promise.resolve(promise).catch(() => {});
  earlyModules.set(key, promise);
  return key;
}

/** Registers an early text promise (used by startup and unit tests). */
export function setEarlyText(url, promise, base) {
  const key = normalizeUrl(url, base);
  Promise.resolve(promise).catch(() => {});
  earlyTexts.set(key, promise);
  return key;
}

/** Clears all pending early promises (for unit tests). */
export function clearEarlyStart() {
  earlyModules.clear();
  earlyTexts.clear();
}

function applyExecutorPlan(plan, { doc, fetchImpl, shaderBase, base }) {
  if (doc?.head && typeof doc.createElement === "function") {
    for (const href of plan.modulepreloads) {
      const link = doc.createElement("link");
      link.rel = "modulepreload";
      link.href = href;
      doc.head.appendChild(link);
    }
  }
  if (typeof fetchImpl === "function") {
    for (const name of plan.shaders) {
      const shaderUrl = new URL(`./shaders/${name}`, shaderBase).href;
      const textPromise = Promise.resolve()
        .then(() => fetchImpl(shaderUrl))
        .then((res) => {
          if (!res || !res.ok) throw new Error(`could not load shader ${name}: HTTP ${res?.status ?? 0}`);
          return res.text();
        });
      setEarlyText(shaderUrl, textPromise, base);
    }
  }
}

/** Executes a planned early start: streaming WASM compiles, WebGPU probe, preloads, and mark. */
export function runEarlyStart(manifest, opts = {}) {
  const search = opts.search ?? globalThis.location?.search ?? "";
  let simd = opts.simd;
  if (simd === undefined) {
    const flag = typeof search === "string" && search.length > 1
      ? new URLSearchParams(search.startsWith("?") ? search : `?${search}`).get("simd")
      : null;
    if (flag === "0") {
      simd = false;
    } else {
      if (cachedSimd === undefined) {
        cachedSimd = typeof WebAssembly === "object"
          && typeof WebAssembly.validate === "function"
          && WebAssembly.validate(SIMD_PROBE);
      }
      simd = cachedSimd;
    }
  }
  const navGpu = globalThis.navigator?.gpu;
  const gpu = opts.gpu !== undefined ? opts.gpu : Boolean(navGpu);
  const base = opts.base ?? globalThis.location?.href ?? import.meta.url;
  const shaderBase = opts.shaderBase ?? import.meta.url;
  const fetchImpl = opts.fetch ?? globalThis.fetch;
  const doc = opts.document !== undefined ? opts.document : globalThis.document;

  const plan = earlyStartPlan(manifest, { simd, gpu, search });
  if (!plan.enabled) return plan;

  if (typeof fetchImpl === "function") {
    for (const entry of plan.wasm) {
      const resolvedEntry = {
        key: normalizeUrl(entry.key, base),
        url: normalizeUrl(entry.url, base),
        fallback: entry.fallback ? normalizeUrl(entry.fallback, base) : null,
      };
      const modPromise = compileEarlyWasm(resolvedEntry, {
        fetch: fetchImpl,
        compileStreaming: opts.compileStreaming,
        compileBytes: opts.compileBytes,
      });
      setEarlyModule(resolvedEntry.key, modPromise, base);
    }
  }

  const shouldProbeAdapter =
    opts.gpu === undefined
    && manifest?.executor === "auto"
    && parseOverride(search) === "auto"
    && typeof navGpu?.requestAdapter === "function";

  if (shouldProbeAdapter) {
    void Promise.resolve()
      .then(() => navGpu.requestAdapter({ powerPreference: "high-performance" }))
      .then((adapter) => isHardwareWebGpuAdapter(adapter))
      .catch(() => false)
      .then((hasHardwareWebGpu) => {
        const resolved = earlyStartPlan(manifest, { simd, gpu: hasHardwareWebGpu, search });
        applyExecutorPlan(resolved, { doc, fetchImpl, shaderBase, base });
      });
  } else {
    applyExecutorPlan(plan, { doc, fetchImpl, shaderBase, base });
  }

  if (typeof globalThis.performance?.mark === "function") {
    globalThis.performance.mark("simbiguity:early-start");
  }
  return plan;
}

// Auto-run when evaluated inside a browser document that carries the manifest.
if (typeof globalThis.document?.getElementById === "function") {
  const el = globalThis.document.getElementById("simbiguity-early");
  if (el && typeof el.textContent === "string" && el.textContent.trim().length > 0) {
    try {
      const manifest = JSON.parse(el.textContent);
      runEarlyStart(manifest);
    } catch {
      // Malformed manifest falls back cleanly to normal on-demand loading.
    }
  }
}
