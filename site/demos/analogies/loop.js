// loop.js — synchronized oscillator stepping and paced multi-canvas frame
// scheduling for the Mechanical/Electrical Analogies demo.

/**
 * Advances the mass-spring oscillator, series RLC circuit, and 3D circuit board
 * in lockstep for `steps` substeps of `dt` seconds, pushing displacement `x`
 * and capacitor charge `q = cp.c * vC` into the oscilloscope plot.
 */
export function stepAnalogiesOscillators({ physics, circuit, circuit3D, cp, dt, steps }) {
  for (let i = 0; i < steps; i++) {
    physics.step(dt);
    const results = circuit.step(dt).parts;

    const x = physics.positions()[3];
    const vC = results[3 * 4];
    const q = cp.c * vC;

    circuit.plotPush(x);
    circuit.plotPush2(q);
  }
  if (steps > 0) {
    circuit3D.advance(dt * steps);
  }
}

/**
 * Warms up the mass-spring and RLC engines for `seconds` of simulated time,
 * sampling the shared plot every `sampleStride` substeps so the initial frame
 * displays a displaced spring and populated waveforms.
 */
export function warmupAnalogies({
  physics,
  circuit,
  circuit3D,
  cp,
  seconds = 2.0,
  dt = 1e-4,
  sampleStride = 100,
}) {
  const totalSteps = Math.max(0, Math.round(seconds / dt));
  const xSamples = [];
  const qSamples = [];
  for (let i = 0; i < totalSteps; i++) {
    physics.step(dt);
    const results = circuit.step(dt).parts;
    if (sampleStride > 0 && i % sampleStride === 0) {
      const x = physics.positions()[3];
      const q = cp.c * results[3 * 4];
      circuit.plotPush(x);
      circuit.plotPush2(q);
      xSamples.push(x);
      qSamples.push(q);
    }
  }
  const advancedSeconds = totalSteps > 0 ? totalSteps * dt : 0;
  if (totalSteps > 0) {
    circuit3D.advance(advancedSeconds);
  }
  return { totalSteps, advancedSeconds, xSamples, qSamples };
}

/**
 * Creates a non-overlapping, macrotask-paced render loop for the three
 * Analogies canvases (`phys`, `circ`, `plot`) so software WebGL2 backends
 * stay responsive between passes and frames.
 */
export function createAnalogiesLoop({
  step,
  renderPhysics,
  renderCircuit,
  renderPlot,
  onFirstFrame,
  yieldTurn = () => new Promise((r) => setTimeout(r, 0)),
  scheduleFrame = (fn) => requestAnimationFrame(fn),
  cancelFrame = (id) => cancelAnimationFrame(id),
}) {
  let generation = 0;
  let running = false;
  let active = false;
  let readySent = false;
  let rafId = 0;

  async function runOneFrame() {
    if (!running || active) return false;
    active = true;
    const gen = generation;
    try {
      step();
      await yieldTurn();
      if (!running || gen !== generation) return false;

      await renderPhysics();
      await yieldTurn();
      if (!running || gen !== generation) return false;

      await renderCircuit();
      await yieldTurn();
      if (!running || gen !== generation) return false;

      await renderPlot();
      await yieldTurn();
      if (!running || gen !== generation) return false;

      if (!readySent) {
        readySent = true;
        onFirstFrame?.();
      }
      return true;
    } finally {
      active = false;
      if (running) {
        rafId = scheduleFrame(() => { void runOneFrame(); });
      }
    }
  }

  return {
    start() {
      if (running) return;
      running = true;
      rafId = scheduleFrame(() => { void runOneFrame(); });
    },
    stop() {
      running = false;
      generation += 1;
      if (rafId) {
        cancelFrame(rafId);
        rafId = 0;
      }
    },
    invalidate() {
      generation += 1;
    },
    runOneFrame,
  };
}
