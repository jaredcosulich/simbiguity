// worker-scene-actions.js — async worker-mode scene setup, single-frame step,
// and terrain-pick routing for `site/demos/quakes/scene-controller.js`.

/** Creates and pre-steps a quakes scene asynchronously through a worker bridge. */
export async function stepInitialSceneWorker(engine, state) {
  await engine.setTimeScale(state.timeScale);
  await engine.setVisualGain(state.visualGain);
  if (state.scene === "block") {
    await engine.createScene({ scene: "block", paramA: state.blocks, paramB: state.speed, seed: state.seed });
    return engine.step(state.steps > 0 ? state.steps : 160, 0.05);
  }
  if (state.scene === "ofc") {
    await engine.createScene({ scene: "ofc", paramA: state.alpha, paramB: 16000, seed: state.seed });
    return engine.step(state.steps > 0 ? state.steps : 10, 0.05);
  }
  if (state.scene === "triangulate") {
    await engine.createScene({ scene: "triangulate", paramA: state.magnitude, paramB: 0, seed: state.seed });
    await engine.triggerQuake(state.epiX, state.epiY, state.magnitude, { encode: false });
    await engine.setTimeScale(1.0);
    const s = await engine.step(state.steps > 0 ? state.steps : 90, 0.25);
    await engine.setTimeScale(state.timeScale);
    return s;
  }
  if (state.scene === "waves") {
    await engine.createScene({ scene: "waves", paramA: state.magnitude, paramB: 0, seed: state.seed });
    await engine.setTimeScale(1.0);
    const s = await engine.step(state.steps > 0 ? state.steps : 50, 0.2);
    await engine.setTimeScale(state.timeScale);
    return s;
  }
  await engine.createScene({ scene: "town", paramA: state.magnitude, paramB: 10.0, seed: state.seed });
  await engine.setTimeScale(1.0);
  const s = await engine.step(state.steps > 0 ? state.steps : 46, 0.12);
  await engine.setTimeScale(state.timeScale);
  return s;
}

/** Advances one animation step asynchronously through a worker quakes bridge. */
export async function stepAnimationFrameWorker(engine, state, snap) {
  if (state.scene === "block" || state.scene === "ofc") return engine.step(1, 1 / 30);
  if (state.scene === "triangulate") {
    if (snap && snap.readouts.timeS >= snap.readouts.windowS) {
      await engine.triggerQuake(snap.readouts.trueX, snap.readouts.trueY, state.magnitude, { encode: false });
    }
    return engine.step(1, 0.35);
  }
  if (snap && snap.readouts.timeS >= snap.readouts.windowS) {
    const ex = state.scene === "town" ? -10.0 : 0.0;
    await engine.triggerQuake(ex, 0.0, state.magnitude, { encode: false });
  }
  return engine.step(1, 0.22);
}

/** Routes a 3D terrain pick asynchronously through a worker quakes bridge. */
export async function handleTerrainPickWorker(engine, state, snap, hit, stationState) {
  if (state.scene === "triangulate") {
    const xKm = hit.xKm / 0.16;
    const yKm = hit.yKm / 0.16;
    if (state.tool === "station") {
      const next = await engine.setStation(stationState.index, xKm, yKm);
      stationState.index = (stationState.index + 1) % 3;
      return next;
    }
    state.epiX = xKm;
    state.epiY = yKm;
    await engine.triggerQuake(xKm, yKm, state.magnitude, { encode: false });
    return engine.step(30, 0.25);
  }
  if (state.scene === "ofc") {
    const gx = Math.round(((hit.xKm + 20) / 40) * (snap.gridWidth || 36));
    const gy = Math.round(((hit.yKm + 20) / 40) * (snap.gridHeight || 36));
    return engine.triggerQuake(gx, gy, 0);
  }
  if (state.scene === "town" || state.scene === "waves") {
    await engine.triggerQuake(hit.xKm, hit.yKm, state.magnitude, { encode: false });
    return engine.step(12, 0.15);
  }
  return null;
}
