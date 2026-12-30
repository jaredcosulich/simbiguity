// quakes-readouts.js — decodes the 24-element Float64Array readouts buffer
// exported by `simbiguity_quakes_wasm.wasm`.

/** Decodes the 24-element `Float64Array` summary readouts buffer. */
export function decodeReadouts(buf) {
  const code = Math.round(buf[0] ?? 0);
  if (code === 0) {
    const blockCount = Math.round(buf[3] ?? 1);
    if (blockCount <= 1) {
      return {
        sceneCode: 0,
        steps: Math.round(buf[1] ?? 0),
        timeS: buf[2] ?? 0,
        blockCount: 1,
        driverPos: buf[4] ?? 0,
        springForce: buf[5] ?? 0,
        staticFriction: buf[6] ?? 2.4,
        dynamicFriction: buf[7] ?? 1.0,
        stiffness: buf[8] ?? 4.0,
        driverVelocity: buf[9] ?? 0.28,
        slipCount: Math.round(buf[10] ?? 0),
        theoryStickPeriod: buf[11] ?? 0,
        measuredStickPeriod: buf[12] ?? 0,
        periodRatio: buf[13] ?? 0,
        lastSlipDistance: buf[14] ?? 0,
        slipping: (buf[15] ?? 0) > 0.5,
        lastFullPeriod: buf[16] ?? 0,
        theorySlipDuration: buf[17] ?? 0,
      };
    }
    return {
      sceneCode: 0,
      steps: Math.round(buf[1] ?? 0),
      timeS: buf[2] ?? 0,
      blockCount,
      driverPos: buf[4] ?? 0,
      maxForce: buf[5] ?? 0,
      staticFriction: buf[6] ?? 2.2,
      dynamicFriction: buf[7] ?? 0.85,
      coilStiffness: buf[8] ?? 6.0,
      driverVelocity: buf[9] ?? 0.18,
      eventCount: Math.round(buf[10] ?? 0),
      lastMagnitude: buf[11] ?? 0,
      lastRuptureBlocks: Math.round(buf[12] ?? 0),
      slippingBlocks: Math.round(buf[13] ?? 0),
      lastTotalSlip: buf[14] ?? 0,
      slipping: (buf[15] ?? 0) > 0.5,
    };
  }
  if (code === 1) {
    return {
      sceneCode: 1,
      steps: Math.round(buf[1] ?? 0),
      years: buf[2] ?? 0,
      totalEvents: Math.round(buf[3] ?? 0),
      catalogSize: Math.round(buf[4] ?? 0),
      alpha: buf[5] ?? 0.2,
      akiB: buf[6] ?? 0,
      akiBError: buf[7] ?? 0,
      fitB: buf[8] ?? 0,
      fitIntercept: buf[9] ?? 0,
      fitR2: buf[10] ?? 0,
      fitSpan: buf[11] ?? 0,
      maxMagnitude: buf[12] ?? 0,
      lastMagnitude: buf[13] ?? 0,
      lastRuptureCells: Math.round(buf[14] ?? 0),
      lastEpicentreX: buf[15] ?? 0,
      lastEpicentreY: buf[16] ?? 0,
      eventsPerStep: Math.round(buf[17] ?? 20),
      totalStress: buf[18] ?? 0,
    };
  }
  if (code === 2) {
    return {
      sceneCode: 2,
      steps: Math.round(buf[1] ?? 0),
      timeS: buf[2] ?? 0,
      trueX: buf[3] ?? 0,
      trueY: buf[4] ?? 0,
      magnitude: buf[5] ?? 6.0,
      vpKmS: buf[6] ?? 6.0,
      vsKmS: buf[7] ?? 3.5,
      estX: buf[8] ?? NaN,
      estY: buf[9] ?? NaN,
      rmsKm: buf[10] ?? NaN,
      windowS: buf[11] ?? 60.0,
      momentNm: buf[12] ?? 0,
    };
  }
  return {
    sceneCode: code,
    steps: Math.round(buf[1] ?? 0),
    timeS: buf[2] ?? 0,
    magnitude: buf[3] ?? 6.0,
    vpKmS: buf[4] ?? 6.0,
    vsKmS: buf[5] ?? 3.5,
    windowS: buf[6] ?? (code === 4 ? 45.0 : 90.0),
    momentNm: buf[7] ?? 0,
    epiX: buf[8] ?? -10.0,
    epiY: buf[9] ?? 0.0,
    depthKm: buf[10] ?? 10.0,
    sFreqHz: buf[11] ?? 1.6,
    peakDrift2: buf[12] ?? 0,
    peakDrift6: buf[13] ?? 0,
    peakDrift20: buf[14] ?? 0,
    curDrift2: buf[15] ?? 0,
    curDrift6: buf[16] ?? 0,
    curDrift20: buf[17] ?? 0,
  };
}
