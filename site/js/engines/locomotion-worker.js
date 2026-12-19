// locomotion-worker.js — worker-backed client wrapper for
// `simbiguity_locomotion_wasm.wasm`.

/** Creates a worker-backed 3D paddock scene proxy backed by `SimWorkerClient`. */
export function createWorkerPaddockScene(client, opts = {}) {
  let latest = null;
  let unsub = client.onState((entry) => {
    if (entry && entry.readouts) latest = entry;
  });
  const track = (snap) => {
    if (snap && snap.readouts) latest = snap;
    return snap;
  };
  return {
    isWorker: true,
    client,
    initOpts: opts,
    async init(extra = {}) {
      client.clearState();
      client.resetGpuAssets();
      return track(await client.cmd("createPaddock", { ...opts, ...extra }));
    },
    async advance(seconds, extra = {}) {
      return track(await client.cmd("advancePaddock", { seconds, ...extra }));
    },
    async update(patch = {}) {
      return track(await client.cmd("updatePaddock", patch));
    },
    orbit(dYaw, dPitch, extra = {}) {
      client.sendInput({ dYaw, dPitch, ...extra }, { encode: true });
    },
    zoom(factor, extra = {}) {
      client.sendInput({ zoomFactor: factor, ...extra }, { encode: true });
    },
    async encode(width, height) {
      return track(await client.cmd("encode", { width, height }));
    },
    async fingerprint() {
      const res = await client.cmd("fingerprint");
      return res?.fingerprint ?? 0n;
    },
    sendInput(input, sendOpts) { client.sendInput(input, sendOpts); },
    startLoop(loopOpts) { return client.startLoop(loopOpts); },
    stopLoop() { return client.stopLoop(); },
    onState(fn) { return client.onState(fn); },
    sample(nowMs, sampleOpts) { return client.sample(nowMs, sampleOpts); },
    flushGpuAssets(exec) { return client.flushGpuAssets(exec); },
    frame() { return latest?.commands ?? new Uint32Array(0); },
    readouts() { return latest?.readouts ?? null; },
    free() {
      if (unsub) { unsub(); unsub = null; }
      client.clearState();
      client.resetGpuAssets();
      void client.cmd("freePaddock").catch(() => {});
    },
  };
}

/** Wraps a worker-mode locomotion bridge in the same API as `locomotion.js`. */
export function workerLocomotionApi(bridge) {
  const client = bridge.client;
  const cmdData = async (op, args) => (await client.cmd(op, args))?.data;
  return {
    isWorker: true,
    bridge,
    abiVersion: bridge.abiVersion,
    paddock: (opts = {}) => createWorkerPaddockScene(client, opts),
    groundHeight: (terrain = "flat", x = 0) => cmdData("groundHeight", { terrain, x }),
    evalDiagrams: (opts = {}) => cmdData("evalDiagrams", opts),
    evalSwimmer: (opts = {}) => cmdData("evalSwimmer", opts),
    initSwimLive: (opts = {}) => cmdData("initSwimLive", opts),
    stepSwimLive: (opts = {}) => cmdData("stepSwimLive", opts),
    evalFlyer: (opts = {}) => cmdData("evalFlyer", opts),
    initFlyLive: (opts = {}) => cmdData("initFlyLive", opts),
    stepFlyLive: (opts = {}) => cmdData("stepFlyLive", opts),
    terminate: () => bridge.terminate(),
  };
}
