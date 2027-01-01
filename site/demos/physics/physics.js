// Preset/integrator helpers for the physics demo, built on `site/js/engines/physics.js`.

import { CLOTH_SCENES, Integrator } from "../../js/engines/physics.js";

export { CLOTH_SCENES };

/** Maps demo UI integrator labels to the engine's `Integrator` enum value. */
export function integratorCode(method) {
  if (method === "symplectic_euler" || method === "symplectic") return Integrator.SYMPLECTIC_EULER;
  if (method === "explicit_euler" || method === "explicit") return Integrator.EXPLICIT_EULER;
  return Integrator.VELOCITY_VERLET;
}

/** Builds a `World` from `engines/physics.js` for any physics demo preset slug. */
export function createDemoWorld(World, preset = "pendulum", offset = 1e-9, m = 1, k = 100, c = 0.2, f0 = 1, omega = 10) {
  if (preset === "spring") return World.create("spring_mass");
  if (preset === "double_pendulum") return World.doublePendulum(offset);
  if (preset === "ball_pit") return World.ballPit(300);
  if (preset === "cloth") return World.cloth(20);
  if (preset in CLOTH_SCENES) return World.clothScene(preset);
  if (preset === "driven_oscillator") return World.drivenOscillator(m, k, c, f0, omega);
  if (preset === "projectile" || preset === "chain" || preset === "cradle" ||
      preset === "sliding_block" || preset === "orbit" || preset === "binary" ||
      preset === "figure_eight" || preset === "tennis_racket" ||
      preset === "rolling_ramp" || preset === "box_drop" || preset === "spring_mass") {
    return World.create(preset);
  }
  return World.create("pendulum");
}

/** Returns the simulation timestep and substeps per frame for a preset. */
export function presetStepConfig(preset) {
  if (preset === "double_pendulum" || preset === "tennis_racket") {
    return { dt: 1 / 240, substepsPerFrame: 4 };
  }
  return { dt: 1 / 60, substepsPerFrame: 1 };
}

/** Applies URL/UI state parameters (angle, speed, integrator, material, wind) to a PhysicsWorld. */
export function applyDemoParams(physics, state) {
  if (state.preset === "pendulum" && state.angle !== null && state.angle !== undefined) {
    physics.setPendulumAngle(state.angle);
  }
  if (state.preset === "cradle" && state.speed !== null && state.speed !== undefined) {
    physics.setCradleSpeed(state.speed);
  }
  physics.setIntegrator(integratorCode(state.integrator));
  physics.setTimeScale(state.timeScale);
  physics.setRestitution(state.restitution);
  physics.setFriction(state.friction);
  if (state.wind !== null && state.wind !== undefined) physics.setWind(state.wind);
}

/** Pre-steps a world to simulation time `t` seconds using its preset timestep. */
export function advanceWorldToTime(physics, preset, t) {
  if (!physics || typeof t !== "number" || !Number.isFinite(t) || t <= 0) return 0;
  const { dt } = presetStepConfig(preset);
  const steps = Math.round(t / dt);
  for (let i = 0; i < steps; i++) physics.step(dt);
  return steps;
}
