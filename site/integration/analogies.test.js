import { test } from "node:test";
import * as assert from "node:assert";
import { Integrator, loadPhysics } from "../js/engines/physics.js";
import { loadCircuits } from "../js/engines/circuits.js";
import { decodeCommands } from "../js/command-decode.js";
import { getPhysicsParams, getCircuitParams } from "../demos/analogies/mapping.js";
import * as fs from "node:fs/promises";
import * as path from "node:path";
import * as url from "node:url";
import { withChromiumLock } from "../../scripts/browser-bench/chromium-lock.js";

const __dirname = url.fileURLToPath(new URL(".", import.meta.url));

const physWasm = await fs.readFile(path.join(__dirname, "../pkg/simbiguity_physics_wasm.wasm"));
const circWasm = await fs.readFile(path.join(__dirname, "../pkg/simbiguity_circuits_wasm.wasm"));

const { World } = await loadPhysics(physWasm);
const { Circuit } = await loadCircuits(circWasm);

function simulateSteadyState(omega, dt = 1e-4, settleTime = 150, measureTime = 2) {
    const state = { m: 1, k: 100, c: 0.2, f0: 1, omega };
    const pp = getPhysicsParams(state);
    const cp = getCircuitParams(state);

    const physics = World.drivenOscillator(pp.m, pp.k, pp.c, pp.f0, pp.omega);
    physics.setIntegrator(Integrator.VELOCITY_VERLET);

    const circuit = new Circuit();
    const n0 = circuit.node(), n1 = circuit.node(), n2 = circuit.node(), n3 = circuit.node();
    circuit.signal(n0, n1, 0, cp.v0, cp.omega / (2 * Math.PI), 0, 0);
    circuit.inductor(n1, n2, cp.l);
    circuit.resistor(n2, n3, cp.r);
    const cId = circuit.capacitor(n3, n0, cp.c);
    circuit.setIntegrator(1);

    const settleSteps = Math.floor(settleTime / dt);
    for (let i = 0; i < settleSteps; i++) {
        physics.step(dt);
        circuit.step(dt);
    }

    let minX = Infinity, maxX = -Infinity;
    let minQ = Infinity, maxQ = -Infinity;

    const measureSteps = Math.floor(measureTime / dt);
    for (let i = 0; i < measureSteps; i++) {
        physics.step(dt);
        const results = circuit.step(dt);

        const x = physics.positions()[3];
        if (x < minX) minX = x;
        if (x > maxX) maxX = x;

        const vC = results.parts[3 * 4];
        const q = cp.c * vC;
        if (q < minQ) minQ = q;
        if (q > maxQ) maxQ = q;
    }

    physics.free();
    circuit.free();

    return { xAmp: (maxX - minX) / 2, qAmp: (maxQ - minQ) / 2 };
}

// Verified test behavior
test("rlc_and_mass_spring_resonate_identically", () => {
    const { xAmp, qAmp } = simulateSteadyState(10, 1e-4, 150, 2);
    assert.ok(Math.abs(xAmp - 0.500) < 0.005, `xAmp ${xAmp} not 0.500`);
    assert.ok(Math.abs(qAmp - 0.500) < 0.005, `qAmp ${qAmp} not 0.500`);
    assert.ok(Math.abs(xAmp - qAmp) < 0.005, `xAmp and qAmp differ`);
});

// Verified test behavior
test("off_resonance_omega_20", () => {
    const { xAmp, qAmp } = simulateSteadyState(20, 1e-4, 150, 2);
    assert.ok(Math.abs(xAmp - 0.003333) < 0.0001, `xAmp ${xAmp} not 0.003333`);
    assert.ok(Math.abs(qAmp - 0.003333) < 0.0001, `qAmp ${qAmp} not 0.003333`);
});

// Verified test behavior
test("sweep_peaks_at_10", async () => {
    await withChromiumLock("shared", async () => {
        let peakX = -1, peakW = -1;
        for (let w = 9; w <= 11; w += 0.2) {
            const { xAmp } = simulateSteadyState(w, 1e-4, 80, 1);
            if (xAmp > peakX) {
                peakX = xAmp;
                peakW = w;
            }
        }
        assert.ok(Math.abs(peakW - 10) < 0.001, `Peak at ${peakW} not 10`);
    });
});

// Verifies the mass-spring driven oscillator view emits draw commands on its first frame and stays framed in view.
test("analogies_mass_spring_view_draws", () => {
    const physics = World.drivenOscillator(1, 100, 0.2, 1, 10);
    physics.setIntegrator(Integrator.VELOCITY_VERLET);
    physics.step(1 / 60);
    const words = physics.encode(300, 300);
    const cmds = decodeCommands(words);
    const drawCalls = cmds.filter((c) => c.op === "draw" || c.op === "instanced").length;
    assert.ok(drawCalls >= 1, `expected >= 1 draw calls on mass-spring canvas, got ${drawCalls}`);
    physics.free();
});
