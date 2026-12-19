import { createMeshUploader } from './mesh-upload.js';
import { flushAndAwaitFence } from '../../js/gl-pace.js';

/** Formats log10 angular separation between the two double pendulums' lower bobs. */
export function computeDoublePendulumLogDiff(pos) {
    const angle1 = Math.atan2(pos[7] - pos[4], pos[6] - pos[3]);
    const angle2 = Math.atan2(pos[16] - pos[13], pos[15] - pos[12]);
    let diff = Math.abs(angle1 - angle2);
    if (diff === 0) diff = 1e-16;
    return Math.log10(diff).toFixed(2);
}

export function startPhysicsLoop(
    getPhysics,
    executor,
    canvas,
    getState,
    readouts,
    onFirstFrame
) {
    let frameCount = 0;
    let lastFpsTime = performance.now();
    let isRunning = true;
    let inFlight = false;
    let readySent = false;
    const meshes = createMeshUploader(executor);
    const yieldTurn = () => new Promise((r) => setTimeout(r, 0));

    async function loop() {
        if (!isRunning || inFlight) return;
        inFlight = true;
        try {
            const now = performance.now();
            frameCount++;
            if (now - lastFpsTime >= 1000) {
                readouts.updateFps(frameCount);
                frameCount = 0;
                lastFpsTime = now;
            }

            const physics = getPhysics();
            if (physics) {
                physics.step(1 / 60);

                readouts.update(physics.time, physics.stepTimeMs, physics.momentum);
                const e = physics.energy();
                readouts.updateEnergy({
                    kinetic: e.kinetic,
                    potential_gravity: e.gravity,
                    potential_spring: e.spring,
                    total: e.total,
                });

                // Encoding builds the frame's scene, which may add meshes (a
                // cloth's first frame), so upload new ones after it.
                const commands = physics.encode(canvas.width, canvas.height);
                meshes.sync(physics);
                await yieldTurn();
                if ((readySent || commands.length <= 8000) && typeof executor.executePaced === 'function') {
                    await executor.executePaced(commands);
                } else {
                    executor.execute(commands, canvas.width, canvas.height);
                }

                const state = getState();
                if (state.preset === 'double_pendulum') {
                    readouts.updateChaosAngle(computeDoublePendulumLogDiff(physics.positions()));
                } else {
                    readouts.updateChaosAngle(null);
                }
                if (!readySent) {
                    readySent = true;
                    onFirstFrame?.();
                    if (typeof document !== 'undefined' && document.body?.dataset) {
                        document.body.dataset.ready = 'true';
                    }
                }
                if (executor.gl) {
                    await flushAndAwaitFence(executor.gl);
                }
            }
            await yieldTurn();
        } finally {
            inFlight = false;
            if (isRunning) {
                requestAnimationFrame(() => { void loop(); });
            }
        }
    }
    void loop();

    return {
        stop: () => { isRunning = false; }
    };
}
