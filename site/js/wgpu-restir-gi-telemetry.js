// wgpu-restir-gi-telemetry.js — WebGPU `timestamp-query` pass-label inference,
// pure per-pass / per-stage timing aggregation, and async readback for `WebGpuGiEngine`.

/** Maximum compute passes timed per frame via WebGPU `timestamp-query`. */
export const MAX_TS_PASSES = 10;

/** Infers ordered compute-pass labels when a caller omits explicit `passLabels`. */
export function inferGiPassLabels(pairCount, probesActive, upsampleActive = false) {
  const n = Math.max(0, pairCount | 0);
  const labels = [];
  if (probesActive && n > 0) labels.push("gi-probe-trace");
  for (const name of ["gi-restir-initial", "gi-restir-temporal", "gi-restir-spatial"]) {
    if (labels.length < n) labels.push(name);
  }
  const dnEnd = upsampleActive && n > labels.length ? n - 1 : n;
  if (labels.length < dnEnd) labels.push("dn-temporal");
  let atrousIdx = 0;
  while (labels.length < dnEnd) {
    labels.push(`dn-atrous-${atrousIdx}`);
    atrousIdx += 1;
  }
  if (upsampleActive && labels.length < n) labels.push("dn-upsample");
  while (labels.length < n) labels.push(`pass-${labels.length}`);
  return labels.slice(0, n);
}

/**
 * Aggregates ordered per-pass durations (in milliseconds) into a named
 * `perPassMs` map and coarse stage breakdown (`probesMs`, `restirMs`,
 * `denoiseMs`, `upsampleMs`, `totalMs`).
 */
export function aggregateGiPassTimings(
  perPassList,
  { probesActive = false, upsampleActive = false, passLabels = null, refitMs = null } = {},
) {
  if (!Array.isArray(perPassList) || perPassList.length === 0) return null;
  const pairs = perPassList.length;
  let totalMs = 0;
  for (let i = 0; i < pairs; i++) {
    const v = perPassList[i];
    if (typeof v === "number" && Number.isFinite(v) && v > 0) totalMs += v;
  }
  if (totalMs <= 0) return null;

  const labels =
    Array.isArray(passLabels) && passLabels.length === pairs
      ? passLabels
      : inferGiPassLabels(pairs, probesActive, upsampleActive);
  const perPassMs = {};
  for (let i = 0; i < pairs; i++) {
    const v = perPassList[i];
    perPassMs[labels[i]] = typeof v === "number" && Number.isFinite(v) && v >= 0 ? v : 0;
  }
  const off = probesActive ? 1 : 0;
  const hasUpsample = upsampleActive && pairs > off + 3;
  const dnEnd = hasUpsample ? pairs - 1 : pairs;
  let denoiseMs = 0;
  for (let i = off + 3; i < dnEnd; i++) {
    denoiseMs += perPassMs[labels[i]] ?? 0;
  }
  const upsampleMs = hasUpsample ? (perPassMs[labels[pairs - 1]] ?? 0) : 0;
  return {
    totalMs,
    perPassMs,
    stageMs: {
      probesMs: probesActive ? (perPassMs[labels[0]] ?? 0) : 0,
      restirMs:
        (perPassMs[labels[off]] ?? 0) +
        (perPassMs[labels[off + 1]] ?? 0) +
        (perPassMs[labels[off + 2]] ?? 0),
      denoiseMs,
      upsampleMs,
      totalMs,
      refitMs,
      perPassMs,
    },
  };
}

/** Maps resolved GPU timestamp queries into per-stage and per-pass millisecond telemetry. */
export function startGiTimestampReadback(
  state,
  queryCount,
  probesActive,
  upsampleActive = false,
  passLabels = null,
) {
  if (!state.tsReadBuf || state.tsPending || queryCount < 2) return;
  state.tsPending = true;
  state.tsReadBuf
    .mapAsync(globalThis.GPUMapMode.READ)
    .then(() => {
      const ts = new BigUint64Array(state.tsReadBuf.getMappedRange(0, queryCount * 8));
      const pairs = Math.floor(queryCount / 2);
      const perPassList = [];
      for (let i = 0; i < pairs; i++) {
        const dt = ts[i * 2 + 1] >= ts[i * 2] ? Number(ts[i * 2 + 1] - ts[i * 2]) : 0;
        perPassList.push(dt / 1e6);
      }
      state.tsReadBuf.unmap();
      const summary = aggregateGiPassTimings(perPassList, {
        probesActive,
        upsampleActive,
        passLabels,
        refitMs: state.lastRefitMs,
      });
      if (summary) {
        state.lastGiGpuMs = summary.totalMs;
        state.lastPerPassMs = summary.perPassMs;
        state.lastStageMs = summary.stageMs;
        globalThis.__browserBenchProbe?.recordGiSample?.(
          state.lastGiGpuMs,
          state.lastStageMs,
          state.lastRefitMs,
        );
      }
    })
    .catch(() => {})
    .finally(() => {
      state.tsPending = false;
    });
}
