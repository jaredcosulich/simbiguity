// Pure walk-mode telemetry probe script, viewport constants, quality-rung
// selector, and HUD frame-time readout parser for the Flagship Period Room.

export const WALK_VIEWPORT = Object.freeze({ width: 1440, height: 900, dpr: 2 });

/**
 * In-page probe script for walk-mode benchmarking: tracks rAF intervals inside
 * explicit `startWalk()` / `stopWalk()` windows (with pause/resume around canvas
 * captures so DevTools screenshots never pollute rAF intervals), records quality
 * rung history, reads `flagship:first-picture` and `flagship:ready` marks, counts
 * WebGPU `uncapturederror` events, and injects an optional `slowMs` per-frame stall
 * when verifying `--slow-demo`.
 */
export function buildWalkProbeInitScript({ slowMs = 0 } = {}) {
  const safeSlowMs = Number.isFinite(slowMs) && slowMs > 0 ? slowMs : 0;
  return `(() => {
    const SLOW_MS = ${JSON.stringify(safeSlowMs)};
    function spinWait(ms) {
      if (ms <= 0) return;
      const until = performance.now() + ms;
      while (performance.now() < until) { /* deliberate slowdown */ }
    }
    const state = {
      recording: false,
      paused: false,
      lastRaf: null,
      intervals: [],
      rungs: [],
      scales: [],
      giGpuMs: [],
      giPerPass: {},
      uncapturedErrors: 0,
      uncapturedErrorMessages: [],
    };
    function hookDevice(device) {
      if (!device || device.__simbiguityErrorHooked || typeof device.addEventListener !== "function") {
        return device;
      }
      device.__simbiguityErrorHooked = true;
      device.addEventListener("uncapturederror", (ev) => {
        state.uncapturedErrors += 1;
        const msg = ev?.error?.message || String(ev?.error || "WebGPU uncapturederror");
        if (state.uncapturedErrorMessages.length < 16) {
          state.uncapturedErrorMessages.push(msg);
        }
      });
      return device;
    }
    function wrapAdapter(adapter) {
      if (!adapter || adapter.__simbiguityDeviceWrapped || typeof adapter.requestDevice !== "function") {
        return adapter;
      }
      adapter.__simbiguityDeviceWrapped = true;
      const origReq = adapter.requestDevice.bind(adapter);
      adapter.requestDevice = async function (...args) {
        const device = await origReq(...args);
        return hookDevice(device);
      };
      return adapter;
    }
    if (typeof GPUAdapter !== "undefined" && GPUAdapter?.prototype?.requestDevice) {
      const protoReq = GPUAdapter.prototype.requestDevice;
      GPUAdapter.prototype.requestDevice = async function (...args) {
        const device = await protoReq.apply(this, args);
        return hookDevice(device);
      };
    }
    if (navigator?.gpu && typeof navigator.gpu.requestAdapter === "function") {
      const origAdapter = navigator.gpu.requestAdapter.bind(navigator.gpu);
      navigator.gpu.requestAdapter = async function (...args) {
        const adapter = await origAdapter(...args);
        return wrapAdapter(adapter);
      };
    }
    const origRaf = window.requestAnimationFrame.bind(window);
    window.requestAnimationFrame = function (cb) {
      return origRaf((ts) => {
        const start = performance.now();
        if (state.recording && !state.paused) {
          if (state.lastRaf !== null) {
            state.intervals.push(start - state.lastRaf);
          }
          state.lastRaf = start;
          const rung = document.body?.dataset?.qualityRung;
          if (rung) state.rungs.push(rung);
          const scaleText = document.getElementById("r-scale")?.textContent;
          if (scaleText) state.scales.push(scaleText);
          const exec = window.__simbiguityLastExecutor;
          const giMs = exec?.lastGiGpuMs?.();
          if (typeof giMs === "number" && Number.isFinite(giMs) && giMs > 0) {
            state.giGpuMs.push(giMs);
          }
          const perPass = exec?.lastGiPerPassMs?.() ?? exec?.lastGiStageMs?.()?.perPassMs ?? null;
          if (perPass && typeof perPass === "object") {
            for (const [k, v] of Object.entries(perPass)) {
              if (typeof v === "number" && Number.isFinite(v) && v >= 0) {
                (state.giPerPass[k] ??= []).push(v);
              }
            }
          }
        }
        try {
          cb(ts);
        } finally {
          if (state.recording && !state.paused && SLOW_MS > 0) spinWait(SLOW_MS);
        }
      });
    };
    window.__flagshipWalkProbe = {
      startWalk() {
        state.intervals = [];
        state.rungs = [];
        state.scales = [];
        state.giGpuMs = [];
        state.giPerPass = {};
        state.lastRaf = null;
        state.paused = false;
        state.recording = true;
      },
      pauseWalk() {
        state.paused = true;
        state.lastRaf = null;
      },
      resumeWalk() {
        state.lastRaf = null;
        state.paused = false;
      },
      stopWalk() {
        state.recording = false;
        state.paused = false;
        const giPerPass = {};
        for (const [k, arr] of Object.entries(state.giPerPass)) {
          giPerPass[k] = [...arr];
        }
        return {
          intervals: [...state.intervals],
          rungs: [...state.rungs],
          scales: [...state.scales],
          giGpuMs: [...state.giGpuMs],
          giPerPass,
        };
      },
      readUncapturedErrors() {
        return {
          count: state.uncapturedErrors,
          messages: [...state.uncapturedErrorMessages],
        };
      },
      readLoadMarks() {
        const first = performance.getEntriesByName("flagship:first-picture");
        const ready = performance.getEntriesByName("flagship:ready");
        return {
          firstPictureMs: first.length > 0 ? first[first.length - 1].startTime : null,
          readyMs: ready.length > 0 ? ready[ready.length - 1].startTime : null,
        };
      },
    };
  })();`;
}

const RUNG_RANK = Object.freeze({
  full: 0,
  "gi-scale": 1,
  "gi-samples": 2,
  "render-scale": 3,
  shadows: 4,
  "probe-gi": 5,
});

/** Picks the lowest-quality (highest-rank) governor rung observed during a walk. */
export function selectPeakQualityRung(rungs) {
  if (!Array.isArray(rungs) || rungs.length === 0) return "full";
  let best = "full";
  let bestRank = 0;
  for (const r of rungs) {
    const rank = RUNG_RANK[r] ?? -1;
    if (rank > bestRank) {
      bestRank = rank;
      best = r;
    }
  }
  return best;
}

/** Parses `"12.4 ms"` from `#r-frame` into a finite millisecond number, or `null`. */
export function parseFrameReadoutMs(text) {
  if (typeof text !== "string") return null;
  const m = text.match(/(\d+(?:\.\d+)?)\s*ms/i);
  if (!m) return null;
  const val = Number(m[1]);
  return Number.isFinite(val) ? val : null;
}
