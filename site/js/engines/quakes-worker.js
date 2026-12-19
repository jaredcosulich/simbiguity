// quakes-worker.js — worker-backed client wrapper for `simbiguity_quakes_wasm.wasm`.

/** Unpacks a worker snapshot entry into the quakes demo snapshot shape. */
export function unpackQuakesSnap(entry) {
  if (!entry || !entry.meta) return null;
  const b = entry.buffers ?? {};
  return {
    ...entry.meta,
    blocks: b.blocks ?? new Float64Array(0),
    history: b.history ?? new Float64Array(0),
    stress: b.stress ?? new Float32Array(0),
    rupture: b.rupture ?? new Float32Array(0),
    histogram: b.histogram ?? new Float64Array(0),
    stations: b.stations ?? new Float64Array(0),
    seismograms: b.seismograms ?? new Float32Array(0),
    commands: entry.commands ?? b.commands ?? null,
    stepMs: entry.stepMs ?? 0,
    encodeMs: entry.encodeMs ?? 0,
  };
}

/** Wraps a worker-mode quakes bridge in the same async/streaming API as `quakes.js`. */
export function wrapWorkerQuakesBridge(bridge) {
  const client = bridge.client;
  let latestEntry = null;
  let viewport = { width: 720, height: 450 };

  const track = (entry) => {
    if (entry && entry.meta) latestEntry = entry;
    return unpackQuakesSnap(entry);
  };
  client.onState((entry) => {
    if (entry && entry.meta) latestEntry = entry;
  });

  return {
    isWorker: true,
    bridge,
    client,
    setViewport(width, height) {
      if (width > 0 && height > 0) viewport = { width: width | 0, height: height | 0 };
    },
    async createScene({ scene = "town", paramA = 6.0, paramB = 10.0, seed = 42, encode = false } = {}) {
      client.clearState();
      client.resetGpuAssets();
      return track(await client.cmd("createScene", { scene, paramA, paramB, seed, encode, ...viewport }));
    },
    async step(steps = 1, dt = 1 / 30, opts = {}) {
      return track(await client.cmd("step", { steps, dt, ...viewport, ...opts }));
    },
    async setParams(paramA, paramB = -1, paramC = -1, opts = {}) {
      return track(await client.cmd("setParams", { paramA, paramB, paramC, ...viewport, ...opts }));
    },
    async dragDriver(value, isAbsolute = false, opts = {}) {
      return track(await client.cmd("dragDriver", { value, isAbsolute, ...viewport, ...opts }));
    },
    async triggerQuake(xKm, yKm, magnitude = -1, opts = {}) {
      return track(await client.cmd("triggerQuake", { xKm, yKm, magnitude, ...viewport, ...opts }));
    },
    async setStation(index, xKm, yKm, opts = {}) {
      return track(await client.cmd("setStation", { index, xKm, yKm, ...viewport, ...opts }));
    },
    setTimeScale(scale) { return client.cmd("setTimeScale", { scale }); },
    setVisualGain(gain, opts = {}) { return client.cmd("setVisualGain", { gain, ...viewport, ...opts }); },
    orbit(dYaw, dPitch) { client.sendInput({ dYaw, dPitch, ...viewport }, { encode: true }); },
    zoom(factor) { client.sendInput({ zoomFactor: factor, ...viewport }, { encode: true }); },
    setCamera(tx, ty, tz, yaw, pitch, distance, opts = {}) {
      return client.cmd("setCamera", { tx, ty, tz, yaw, pitch, distance, ...viewport, ...opts });
    },
    async pick(ndcX, ndcY) {
      const res = await client.cmd("pick", { ndcX, ndcY });
      return res?.hit ?? null;
    },
    async snapshot(opts = {}) { return track(await client.cmd("snapshot", { ...viewport, ...opts })); },
    async encode(width, height) {
      if (width > 0 && height > 0) viewport = { width: width | 0, height: height | 0 };
      return track(await client.cmd("encode", viewport));
    },
    frame() { return latestEntry?.commands ?? new Uint32Array(0); },
    sample(nowMs, opts) { return client.sample(nowMs, opts); },
    unpackEntry: unpackQuakesSnap,
    onState(fn) { return client.onState((entry, msg) => fn(unpackQuakesSnap(entry), entry, msg)); },
    startLoop(opts) { return client.startLoop(opts); },
    stopLoop() { return client.stopLoop(); },
    flushGpuAssets(exec) { return client.flushGpuAssets(exec); },
    resetGpuAssets() { client.resetGpuAssets(); },
    terminate() { bridge.terminate(); },
  };
}
