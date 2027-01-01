// boot-timer.js — fault-tolerant boot phase timer backed by Performance marks and measures.

/**
 * Creates a boot phase timer backed by `perf.mark` / `perf.measure`.
 * Tolerates missing or throwing Performance APIs so demo startup never fails.
 * @param {Performance | null | undefined} [perf]
 */
export function createBootTimer(perf = globalThis.performance) {
  const timings = {};
  return {
    timings,
    mark(name) {
      try {
        if (typeof perf?.mark === "function") perf.mark(name);
      } catch {}
    },
    measure(name, start, end) {
      try {
        if (typeof perf?.measure === "function") {
          const m = perf.measure(name, start, end);
          if (m && Number.isFinite(m.duration)) {
            timings[name] = Math.round(m.duration * 100) / 100;
          }
        }
      } catch {}
    },
  };
}
