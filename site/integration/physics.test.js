import { test, describe } from 'node:test';
import assert from 'node:assert';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { loadPhysics } from '../js/engines/physics.js';
import { decodeCommands, NO_TEXTURE } from '../js/command-decode.js';
import { drawFrame } from '../examples/box-drop/draw-frame.js';
import {
    computeDoublePendulumLogDiff,
    formatHangingChainReadout,
    formatTennisRacketReadout,
} from '../demos/physics/loop.js';
import { advanceWorldToTime, createDemoWorld, integratorCode } from '../demos/physics/physics.js';
import { parseState } from '../demos/physics/state.js';

function lowerRodAngleDiff(pos) {
    const a1 = Math.atan2(pos[7] - pos[4], pos[6] - pos[3]);
    const a2 = Math.atan2(pos[16] - pos[13], pos[15] - pos[12]);
    let diff = Math.abs(a1 - a2);
    if (diff > Math.PI) diff = 2 * Math.PI - diff;
    return diff;
}

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const wasmPath = path.join(__dirname, '../pkg/simbiguity_physics_wasm.wasm');
const wasmBytes = fs.readFileSync(wasmPath);

async function getPhysics() {
    return await loadPhysics(wasmBytes);
}

describe('Physics WASM behaviour', () => {
    // Verified test behavior
    test('orbit_explicit_euler_gains_energy_verlet_does_not', async () => {
        const { World } = await getPhysics();
        const dt = 1e-3;
        const steps = Math.floor(10 * 2 * Math.PI / dt);
        
        const simE = createDemoWorld(World, "orbit");
        simE.setIntegrator(integratorCode("explicit"));
        const e0E = simE.energy().total;
        for (let i = 0; i < steps; i++) simE.step(dt);
        const e1E = simE.energy().total;
        assert(e1E > e0E * 1.01, `Expected Euler energy to rise by >1%. Initial: ${e0E}, Final: ${e1E}`);
        simE.free();

        const simV = createDemoWorld(World, "orbit");
        simV.setIntegrator(integratorCode("verlet"));
        const e0V = simV.energy().total;
        for (let i = 0; i < steps; i++) simV.step(dt);
        const e1V = simV.energy().total;
        const drift = Math.abs((e1V - e0V) / e0V);
        assert(drift < 1e-6, `Expected Verlet relative drift < 1e-6, got ${drift}`);
        simV.free();
    });

    // Twin pendulums nudged by 1e-9 rad still agree to within 1e-6 rad after 1 s at 240 Hz.
    test('double_pendulum_twins_agree_at_first', async () => {
        const { World } = await getPhysics();
        const dt = 1 / 240;
        const sim = createDemoWorld(World, "double_pendulum", 1e-9);
        try {
            assert.strictEqual(sim.positions().length, 18);
            for (let i = 0; i < 240; i++) sim.step(dt);
            const pos = sim.positions();
            const diff1s = lowerRodAngleDiff(pos);
            assert(diff1s <= 1e-6, `Expected separation <= 1e-6 rad after 1 s, got ${diff1s}`);
            const logStr = computeDoublePendulumLogDiff(pos);
            assert(logStr !== null && Number.isFinite(Number(logStr)), `Expected finite readout, got ${logStr}`);
        } finally {
            sim.free();
        }
    });

    // Twin pendulums nudged by 1e-9 rad diverge past 0.1 rad within 30 s at 240 Hz and produce a finite readout.
    test('double_pendulum_twins_diverge', async () => {
        const { World } = await getPhysics();
        const dt = 1 / 240;
        const sim = createDemoWorld(World, "double_pendulum", 1e-9);
        try {
            let maxDiff = 0;
            for (let i = 0; i < 240 * 30; i++) {
                sim.step(dt);
                if ((i + 1) % 24 === 0) {
                    const d = lowerRodAngleDiff(sim.positions());
                    if (d > maxDiff) maxDiff = d;
                }
            }
            const pos = sim.positions();
            const finalDiff = lowerRodAngleDiff(pos);
            if (finalDiff > maxDiff) maxDiff = finalDiff;
            assert(maxDiff >= 0.1, `Expected separation >= 0.1 rad within 30 s, got max ${maxDiff} (final ${finalDiff})`);
            const logStr = computeDoublePendulumLogDiff(pos);
            assert(logStr !== null && Number.isFinite(Number(logStr)), `Expected finite readout, got ${logStr}`);
        } finally {
            sim.free();
        }
    });

    // Verified test behavior
    test('Cradle', async () => {
        const { World } = await getPhysics();
        const sim = createDemoWorld(World, "cradle");
        const dt = 1e-3;
        // Wait for first impact. Ball 0 starts at x = -1, v = 1. Impact happens near x = 0.
        // It takes around 1 second.
        let last_speed = 0;
        for (let i = 0; i < 1500; i++) {
            const pos = sim.positions(); // last ball is index 4 (12, 13, 14)
            sim.step(dt);
            const pos2 = sim.positions();
            const vx = (pos2[12] - pos[12]) / dt;
            if (Math.abs(vx) > 0.5) {
                last_speed = Math.abs(vx);
                break;
            }
        }
        assert(Math.abs(last_speed - 1.0) < 1e-3, `Expected speed 1.0, got ${last_speed}`);
        sim.free();
    });

    // Verified test behavior
    test('Cloth 20x20', async () => {
        const { World } = await getPhysics();
        const sim = createDemoWorld(World, "cloth");
        const p0 = sim.positions();
        for (let i = 0; i < 500; i++) sim.step(0.01);
        const p1 = sim.positions();
        // Corners are 0 and 19. They should not move at all.
        assert.strictEqual(p0[0], p1[0]);
        assert.strictEqual(p0[1], p1[1]);
        assert.strictEqual(p0[2], p1[2]);
        assert.strictEqual(p0[19*3], p1[19*3]);
        assert.strictEqual(p0[19*3+1], p1[19*3+1]);
        assert.strictEqual(p0[19*3+2], p1[19*3+2]);
        sim.free();
    });

    // Verified test behavior
    test('Replay', async () => {
        const { World } = await getPhysics();
        const simA = createDemoWorld(World, "cradle");
        const simB = createDemoWorld(World, "cradle");
        for (let i = 0; i < 1000; i++) {
            simA.step(0.01);
            simB.step(0.01);
        }
        const pA = simA.positions();
        const pB = simB.positions();
        assert.strictEqual(pA.length, pB.length);
        for (let i = 0; i < pA.length; i++) {
            assert.ok(Object.is(pA[i], pB[i]));
        }
        simA.free();
        simB.free();
    });

    // Reads the real six-particle positions built by the WASM double_pendulum preset rather than a hand-made array.
    test('reads real positions from the WASM double_pendulum preset', async () => {
        const { World } = await getPhysics();
        const sim = createDemoWorld(World, "double_pendulum", 1e-9);
        try {
            const pos = sim.positions();
            assert.strictEqual(pos.length, 18);
            assert.strictEqual(computeDoublePendulumLogDiff(pos), "-9.00");
        } finally {
            sim.free();
        }
    });

    // Steps real WASM worlds to the target snapshot time using the preset timestep.
    test('advanceWorldToTime pre-steps real WASM presets to target time', async () => {
        const { World } = await getPhysics();
        const doubleSim = createDemoWorld(World, "double_pendulum", 1e-9);
        const pendSim = createDemoWorld(World, "pendulum");
        try {
            const nDouble = advanceWorldToTime(doubleSim, "double_pendulum", 0.5);
            assert.strictEqual(nDouble, 120);
            assert.ok(Math.abs(doubleSim.time - 0.5) < 1e-9);

            const nPend = advanceWorldToTime(pendSim, "pendulum", 1);
            assert.strictEqual(nPend, 60);
            assert.ok(Math.abs(pendSim.time - 1.0) < 1e-9);
        } finally {
            doubleSim.free();
            pendSim.free();
        }
    });

    // Verified test behavior
    test('Every preset', async () => {
        const { World } = await getPhysics();
        const presets = ["pendulum", "spring", "projectile", "chain", "double_pendulum", "cradle", "ball_pit", "sliding_block", "orbit", "binary", "figure_eight", "cloth"];
        for (const p of presets) {
            const sim = createDemoWorld(World, p);
            for (let i = 0; i < 100; i++) sim.step(0.016);
            const pos = sim.positions();
            assert.ok(pos.length > 0, `Preset ${p} produced empty positions`);
            assert.ok(pos.every(Number.isFinite), `Preset ${p} produced non-finite position`);
            sim.free();
        }
    });

    // Real WASM double_pendulum starts at 1e-9 rad log-separation and advances deterministically via advanceWorldToTime.
    test('advanceWorldToTime_and_double_pendulum_initial_log_diff', async () => {
        const { World } = await getPhysics();
        const doubleSim = createDemoWorld(World, "double_pendulum", 1e-9);
        const pendSim = createDemoWorld(World, "pendulum");
        try {
            const pos = doubleSim.positions();
            assert.strictEqual(pos.length, 18);
            assert.strictEqual(computeDoublePendulumLogDiff(pos), "-9.00");
            const nDouble = advanceWorldToTime(doubleSim, "double_pendulum", 0.5);
            assert.strictEqual(nDouble, 120);
            assert.ok(Math.abs(doubleSim.time - 0.5) < 1e-9);
            const nPend = advanceWorldToTime(pendSim, "pendulum", 1);
            assert.strictEqual(nPend, 60);
            assert.ok(Math.abs(pendSim.time - 1.0) < 1e-9);
        } finally {
            doubleSim.free();
            pendSim.free();
        }
    });

    // draw_frame_uploads_textures_referenced_by_box_drop_wasm: loads the real
    // physics WASM bridge, encodes a box_drop frame, and verifies every texture id
    // bound in the decoded command buffer was uploaded before execute.
    test('draw_frame_uploads_textures_referenced_by_box_drop_wasm', async () => {
        const physics = await getPhysics();
        const world = physics.World.create("box_drop");
        try {
            world.step(1 / 60);
            const uploadedMeshes = new Map();
            const uploadedTextures = new Set();
            let executed = false;
            let boundIds = [];
            const gpu = {
                hasMesh: (id) => uploadedMeshes.has(id),
                uploadMesh: (id, verts, idx, surface) => {
                    assert.strictEqual(executed, false, `mesh ${id} must be uploaded before execute`);
                    uploadedMeshes.set(id, { verts, idx, surface });
                },
                hasTexture: (id) => uploadedTextures.has(id),
                uploadTexture: (id, w, h, pixels) => {
                    assert.strictEqual(executed, false, `texture ${id} must be uploaded before execute`);
                    assert.ok(w > 0 && h > 0 && pixels.length === w * h * 4, `texture ${id} must carry valid RGBA8 pixels`);
                    uploadedTextures.add(id);
                },
                execute: (words) => {
                    executed = true;
                    const cmds = decodeCommands(words);
                    for (const cmd of cmds) {
                        if (cmd.op === "textures") {
                            for (const id of cmd.ids) {
                                if (id !== NO_TEXTURE) {
                                    boundIds.push(id);
                                    assert.ok(
                                        uploadedTextures.has(id),
                                        `CommandBufferError: texture ${id} was never uploaded`,
                                    );
                                }
                            }
                        }
                    }
                },
            };

            drawFrame(world, gpu, { width: 960, height: 540 });
            assert.strictEqual(executed, true);
            assert.ok(boundIds.length > 0, "box_drop frame must bind at least one procedural texture");
            assert.ok(uploadedMeshes.size > 0, "box_drop frame must upload meshes");
        } finally {
            world.free();
        }
    });

    // Steps the real WASM tennis_racket preset past two flips and verifies the live flip interval and Landau readout.
    test('tennis_racket_live_and_landau_readout_matches_closed_form', async () => {
        const { World } = await getPhysics();
        const sim = createDemoWorld(World, "tennis_racket");
        try {
            const initial = sim.tennisRacketFlipInterval();
            assert.strictEqual(initial.live, null);
            assert(Math.abs(initial.landau - 1.603897) < 1e-4, `Expected Landau ~1.603897, got ${initial.landau}`);
            assert.strictEqual(formatTennisRacketReadout(initial), "flips every — s (Landau: 1.604 s)");

            advanceWorldToTime(sim, "tennis_racket", 4.0);
            const after = sim.tennisRacketFlipInterval();
            assert(Number.isFinite(after.live), `Expected finite live interval after 4 s, got ${after.live}`);
            assert(
                Math.abs(after.live - after.landau) / after.landau < 0.005,
                `Expected live ${after.live} within 0.5% of Landau ${after.landau}`,
            );
            assert.strictEqual(formatTennisRacketReadout(after), "flips every 1.60 s (Landau: 1.604 s)");
        } finally {
            sim.free();
        }
    });

    // Steps the real WASM hanging_chain cloth scene past two zero crossings and verifies live and Bernoulli period readouts.
    test('hanging_chain_live_and_bernoulli_readout_matches_closed_form', async () => {
        const { World } = await getPhysics();
        const sim = createDemoWorld(World, "hanging_chain");
        try {
            const initial = sim.hangingChainPeriod();
            assert.strictEqual(initial.live, null);
            assert(Math.abs(initial.bernoulli - 1.668368) < 1e-4, `Expected Bernoulli ~1.668368, got ${initial.bernoulli}`);
            assert.strictEqual(formatHangingChainReadout(initial), "period — s (Bernoulli: 1.668 s)");

            advanceWorldToTime(sim, "hanging_chain", 2.0);
            const after = sim.hangingChainPeriod();
            assert(Number.isFinite(after.live), `Expected finite live period after 2 s, got ${after.live}`);
            assert(
                Math.abs(after.live - after.bernoulli) / after.bernoulli < 0.005,
                `Expected live ${after.live} within 0.5% of Bernoulli ${after.bernoulli}`,
            );
            assert.strictEqual(formatHangingChainReadout(after), "period 1.67 s (Bernoulli: 1.668 s)");
        } finally {
            sim.free();
        }
    });
});
