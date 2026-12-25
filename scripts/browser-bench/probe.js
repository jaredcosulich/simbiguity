// In-page browser probe builder: instruments WebAssembly step/encode exports
// and requestAnimationFrame intervals across all 78 demos, and drives a
// self-contained 186-byte WebAssembly reference loop (bit-identical to
// `simbiguity_core::timing::reference_work_loop`) for machine-independent ratio gating.

import { buildReferenceWasmBytes } from "./reference-wasm.js";

const STEP_SUFFIXES = ["_step", "_advance", "_tick", "_solve", "_update", "_simulate"];
const ENCODE_SUFFIXES = ["_encode", "_frame"];

/** Classifies a WASM export name as `"step"`, `"encode"`, or `null`. */
export function classifyWasmExport(name) {
  if (typeof name !== "string" || name.length === 0) return null;
  if (name.endsWith("_step_time_ms") || name.endsWith("_step_exposure")) return null;
  for (const suffix of STEP_SUFFIXES) {
    if (name.endsWith(suffix)) return "step";
  }
  for (const suffix of ENCODE_SUFFIXES) {
    if (name.endsWith(suffix)) return "encode";
  }
  return null;
}

function wasmWrapperSource() {
  return `
    function wrapExports(exportsObj) {
      if (!exportsObj || typeof exportsObj !== "object") return exportsObj;
      state.wasmExportsList.push(exportsObj);
      const wrapped = {};
      for (const prop of Object.keys(exportsObj)) {
        const val = exportsObj[prop];
        const kind = typeof val === "function" ? classify(prop) : null;
        if (!kind) {
          wrapped[prop] = val;
        } else {
          wrapped[prop] = function (...args) {
            const t0 = performance.now();
            const out = val.apply(exportsObj, args);
            if (kind === "step" && SLOW_MS > 0) spinWait(SLOW_MS);
            const dt = performance.now() - t0;
            if (kind === "step") {
              state.pendingStep += dt;
              state.hadStep = true;
            } else {
              state.pendingEncode += dt;
              state.hadEncode = true;
            }
            return out;
          };
        }
      }
      return wrapped;
    }

    function wrapInstance(instance) {
      if (!instance || typeof instance !== "object") return instance;
      const wrapped = wrapExports(instance.exports);
      return Object.create(instance, {
        exports: { value: wrapped, enumerable: true, configurable: true },
      });
    }

    const origInstantiate = WebAssembly.instantiate.bind(WebAssembly);
    WebAssembly.instantiate = async function (source, imports) {
      const res = await origInstantiate(source, imports);
      if (res && res.instance) {
        return { module: res.module, instance: wrapInstance(res.instance) };
      }
      return wrapInstance(res);
    };

    if (typeof WebAssembly.instantiateStreaming === "function") {
      const origStreaming = WebAssembly.instantiateStreaming.bind(WebAssembly);
      WebAssembly.instantiateStreaming = async function (source, imports) {
        const res = await origStreaming(source, imports);
        return { module: res.module, instance: wrapInstance(res.instance) };
      };
    }`;
}

function rafWrapperSource() {
  return `
    const origRaf = window.requestAnimationFrame.bind(window);
    window.requestAnimationFrame = function (cb) {
      if (cb && cb.__simbiguityReadyMarker) {
        return origRaf(cb);
      }
      return origRaf((ts) => {
        const start = performance.now();
        if (state.lastRaf !== null) {
          state.frameIntervals.push(start - state.lastRaf);
        }
        state.lastRaf = start;
        if (state.hadStep) state.stepSamples.push(state.pendingStep);
        if (state.hadEncode) state.encodeSamples.push(state.pendingEncode);
        state.pendingStep = 0;
        state.pendingEncode = 0;
        state.hadStep = false;
        state.hadEncode = false;
        try {
          cb(ts);
        } finally {
          const cost = performance.now() - start;
          state.frameCosts.push(cost);
          if (state.hadStep) state.stepSamples.push(state.pendingStep);
          if (state.hadEncode) state.encodeSamples.push(state.pendingEncode);
          if (window.__pacer && typeof window.__pacer.gpuMs === "number" && Number.isFinite(window.__pacer.gpuMs)) {
            state.gpuSamples.push(window.__pacer.gpuMs);
          }
          const exec = window.__simbiguityLastExecutor;
          if (exec && typeof exec.lastGiGpuMs === "function") {
            const giMs = exec.lastGiGpuMs();
            if (typeof giMs === "number" && Number.isFinite(giMs) && giMs > 0) {
              state.giGpuSamples.push(giMs);
            }
            const stages = typeof exec.lastGiStageMs === "function" ? exec.lastGiStageMs() : null;
            if (stages) state.lastGiStageMs = stages;
          }
        }
      });
    };`;
}

function probeApiSource() {
  const refBytes = [...buildReferenceWasmBytes()];
  return `
    const REF_WASM_BYTES = new Uint8Array(${JSON.stringify(refBytes)});
    let cachedRefFn = null;

    async function loadReferenceFn() {
      if (cachedRefFn) return cachedRefFn;
      const { instance } = await origInstantiate(REF_WASM_BYTES, {});
      cachedRefFn = instance.exports.reference_work_loop;
      return cachedRefFn;
    }

    window.__browserBenchProbe = {
      recordWorkerSample(stepMs, encodeMs) {
        if (typeof stepMs === "number" && Number.isFinite(stepMs) && stepMs > 0) {
          state.stepSamples.push(stepMs);
        }
        if (typeof encodeMs === "number" && Number.isFinite(encodeMs) && encodeMs > 0) {
          state.encodeSamples.push(encodeMs);
        }
      },
      recordGiSample(giMs, stageMs = null, refitMs = null) {
        if (typeof giMs === "number" && Number.isFinite(giMs) && giMs > 0) {
          state.giGpuSamples.push(giMs);
        }
        if (stageMs && typeof stageMs === "object") {
          state.lastGiStageMs = { ...stageMs };
        }
        if (typeof refitMs === "number" && Number.isFinite(refitMs) && refitMs >= 0) {
          state.giRefitSamples.push(refitMs);
        }
      },
      flushPending() {
        if (state.hadStep) {
          state.stepSamples.push(state.pendingStep);
          state.pendingStep = 0;
          state.hadStep = false;
        }
        if (state.hadEncode) {
          state.encodeSamples.push(state.pendingEncode);
          state.pendingEncode = 0;
          state.hadEncode = false;
        }
      },
      readSnapshot() {
        this.flushPending();
        const pacer = window.__pacer;
        const exec = window.__simbiguityLastExecutor;
        if (exec && typeof exec.lastGiGpuMs === "function") {
          const giMs = exec.lastGiGpuMs();
          if (state.giGpuSamples.length === 0 && typeof giMs === "number" && Number.isFinite(giMs) && giMs > 0) {
            state.giGpuSamples.push(giMs);
          }
          const stages = typeof exec.lastGiStageMs === "function" ? exec.lastGiStageMs() : null;
          if (stages) state.lastGiStageMs = { ...stages };
          const refitMs = typeof exec.lastGiRefitMs === "function" ? exec.lastGiRefitMs() : null;
          if (state.giRefitSamples.length === 0 && typeof refitMs === "number" && Number.isFinite(refitMs) && refitMs >= 0) {
            state.giRefitSamples.push(refitMs);
          }
        }
        return {
          frames: Math.max(state.frameCosts.length, pacer?.cost?.count ?? 0),
          stepSamples: [...state.stepSamples],
          encodeSamples: [...state.encodeSamples],
          frameIntervals: [...state.frameIntervals],
          frameCosts: [...state.frameCosts],
          gpuSamples: [...state.gpuSamples],
          giGpuSamples: [...state.giGpuSamples],
          giRefitSamples: [...state.giRefitSamples],
          lastGiStageMs: state.lastGiStageMs ? { ...state.lastGiStageMs } : null,
          pacerStats: pacer && typeof pacer.stats === "function" ? pacer.stats() : null,
        };
      },
      async measureReference(iterations, rounds) {
        const refFn = await loadReferenceFn();
        // Warm up V8 WASM compilation (Liftoff -> TurboFan) and CPU caches so
        // tier-up does not land inside the timed reference rounds.
        refFn(iterations);
        refFn(iterations);
        const refBatch = 4;
        const refSamples = [];
        const subjSamples = [];
        const total = Math.max(1, rounds);
        for (let i = 0; i < total; i++) {
          const beforeSteps = state.stepSamples.length;
          const beforeCosts = state.frameCosts.length;
          const runRef = () => {
            const t0 = performance.now();
            for (let b = 0; b < refBatch; b++) refFn(iterations);
            return (performance.now() - t0) / refBatch;
          };
          const waitFrame = () => new Promise((resolve) => origRaf(() => setTimeout(resolve, 0)));
          let refMs;
          if (i % 2 === 0) {
            refMs = runRef();
            await waitFrame();
          } else {
            await waitFrame();
            refMs = runRef();
          }
          refSamples.push(refMs);
          this.flushPending();
          const latestStep = state.stepSamples.length > beforeSteps
            ? state.stepSamples[state.stepSamples.length - 1]
            : (state.stepSamples.length > 0
                ? state.stepSamples[state.stepSamples.length - 1]
                : (state.frameCosts.length > beforeCosts
                    ? state.frameCosts[state.frameCosts.length - 1]
                    : (state.frameCosts[state.frameCosts.length - 1] ?? 0)));
          subjSamples.push(latestStep);
        }
        return { refSamples, subjSamples };
      },
    };`;
}

/**
 * Produces a self-contained browser init script injected before page scripts run.
 * Wraps `WebAssembly.instantiate`/`instantiateStreaming` and `requestAnimationFrame`
 * so every demo — whether or not it uses `startFrameLoop` or the render bridge —
 * records per-frame step, encode, GPU, and interval samples plus an interleaved
 * `render_timing_reference` ratio check.
 */
export function buildProbeInitScript({ slowMs = 0 } = {}) {
  const safeSlowMs = Number.isFinite(slowMs) && slowMs > 0 ? slowMs : 0;
  return `(() => {
    const STEP_SUFFIXES = ${JSON.stringify(STEP_SUFFIXES)};
    const ENCODE_SUFFIXES = ${JSON.stringify(ENCODE_SUFFIXES)};
    const SLOW_MS = ${JSON.stringify(safeSlowMs)};

    function classify(name) {
      if (typeof name !== "string" || !name) return null;
      if (name.endsWith("_step_time_ms") || name.endsWith("_step_exposure")) return null;
      for (const s of STEP_SUFFIXES) if (name.endsWith(s)) return "step";
      for (const s of ENCODE_SUFFIXES) if (name.endsWith(s)) return "encode";
      return null;
    }

    function spinWait(ms) {
      if (ms <= 0) return;
      const until = performance.now() + ms;
      while (performance.now() < until) { /* deliberate slowdown for budget verification */ }
    }

    const state = {
      stepSamples: [],
      encodeSamples: [],
      frameIntervals: [],
      frameCosts: [],
      gpuSamples: [],
      giGpuSamples: [],
      giRefitSamples: [],
      lastGiStageMs: null,
      pendingStep: 0,
      pendingEncode: 0,
      hadStep: false,
      hadEncode: false,
      lastRaf: null,
      wasmExportsList: [],
    };
    ${wasmWrapperSource()}
    ${rafWrapperSource()}
    ${probeApiSource()}
  })();`;
}
