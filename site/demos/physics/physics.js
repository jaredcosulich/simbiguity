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
