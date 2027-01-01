import { createMeshUploader } from './mesh-upload.js';
import { presetStepConfig } from './physics.js';
import { flushAndAwaitFence } from '../../js/gl-pace.js';
import { isSoftwareExecutor } from '../../js/engines/bridge.js';

/** Formats log10 angular separation between the two double pendulums' lower bobs. */
export function computeDoublePendulumLogDiff(pos) {
    if (!pos || pos.length < 18) return null;
    const angle1 = Math.atan2(pos[7] - pos[4], pos[6] - pos[3]);
    const angle2 = Math.atan2(pos[16] - pos[13], pos[15] - pos[12]);
    let diff = Math.abs(angle1 - angle2);
    if (diff > Math.PI) diff = 2 * Math.PI - diff;
    if (!Number.isFinite(diff)) return null;
    if (diff === 0) diff = 1e-16;
    return Math.log10(diff).toFixed(2);
}

/** Formats the tennis-racket live flip interval beside the Landau elliptic-function prediction. */
export function formatTennisRacketReadout(info) {
    if (!info || !Number.isFinite(info.landau)) return null;
    const landau = info.landau.toFixed(3);
    if (Number.isFinite(info.live)) {
        return `flips every ${info.live.toFixed(2)} s (Landau: ${landau} s)`;
    }
    return `flips every — s (Landau: ${landau} s)`;
}

/** Formats the hanging-chain live swing period beside Bernoulli's Bessel-zero prediction. */
export function formatHangingChainReadout(info) {
    if (!info || !Number.isFinite(info.bernoulli)) return null;
    const bernoulli = info.bernoulli.toFixed(3);
    if (Number.isFinite(info.live)) {
        return `period ${info.live.toFixed(2)} s (Bernoulli: ${bernoulli} s)`;
    }
    return `period — s (Bernoulli: ${bernoulli} s)`;
}

export function drawEnergyHistory(canvas, history) {
    if (!canvas || typeof canvas.getContext !== 'function' || history.length < 2) return null;
    const ctx = canvas.getContext('2d');
    if (!ctx) return null;
    const w = canvas.width;
    const h = canvas.height;
    ctx.clearRect(0, 0, w, h);
    let maxE = 1e-6;
    for (const s of history) {
        if (s.total > maxE) maxE = s.total;
        if (s.kinetic > maxE) maxE = s.kinetic;
    }
    const pad = 6;
    const plotH = h - pad * 2;
    const drawLine = (pick, color) => {
        ctx.strokeStyle = color;
        ctx.lineWidth = 1.5;
        ctx.beginPath();
        for (let i = 0; i < history.length; i++) {
            const x = pad + (i / (history.length - 1)) * (w - pad * 2);
            const y = h - pad - (Math.max(0, pick(history[i])) / maxE) * plotH;
            if (i === 0) ctx.moveTo(x, y);
            else ctx.lineTo(x, y);
        }
        ctx.stroke();
    };
    drawLine((s) => s.total, '#1d6fe2');
    drawLine((s) => s.kinetic, '#e8590c');
    return { width: w, height: h, maxE, samples: history.length, seriesColors: ['#1d6fe2', '#e8590c'] };
}

export function startPhysicsLoop(
    getPhysics,
    executor,
    canvas,
    getState,
    readouts,
    onFirstFrame,
    energyChart = null,
    sound = null
) {
    let frameCount = 0;
    let lastFpsTime = performance.now();
    let isRunning = true;
    let inFlight = false;
    let readySent = false;
    let lastPhysics = null;
    const energyHistory = [];
    const meshes = createMeshUploader(executor);
    const yieldTurn = () => new Promise((r) => setTimeout(r, 0));
    const soft = isSoftwareExecutor(executor);

    async function loop() {
        if (!isRunning || inFlight) return;
        inFlight = true;
        try {
            const now = performance.now();
            frameCount++;
            if (now - lastFpsTime >= 1000) {
                readouts.updateFps(Math.round((frameCount * 1000) / (now - lastFpsTime)));
                frameCount = 0;
                lastFpsTime = now;
            }

            const physics = getPhysics();
            if (physics) {
                if (physics !== lastPhysics) {
                    lastPhysics = physics;
                    energyHistory.length = 0;
                }
                const dpr = soft ? 1 : Math.min(window.devicePixelRatio || 1, 2);
                const targetW = canvas.clientWidth > 0 ? Math.round(canvas.clientWidth * dpr) : canvas.width;
                const targetH = canvas.clientHeight > 0 ? Math.round(canvas.clientHeight * dpr) : canvas.height;
                if (targetW > 0 && targetH > 0 && (canvas.width !== targetW || canvas.height !== targetH)) {
                    canvas.width = targetW;
                    canvas.height = targetH;
                }

                const state = getState();
                const collectSound = Boolean(sound?.isEnabled?.() && typeof physics.impacts === 'function');
                const frameImpacts = collectSound ? [] : null;
                if (state.t === null || state.t === undefined) {
                    const { dt, substepsPerFrame } = presetStepConfig(state.preset);
                    const stepDt = dt * (state.timeScale || 1.0);
                    for (let s = 0; s < substepsPerFrame; s++) {
                        physics.step(stepDt);
                        if (frameImpacts) {
                            const stepImpacts = physics.impacts();
                            for (let i = 0; i < stepImpacts.length; i++) frameImpacts.push(stepImpacts[i]);
                        }
                    }
                }
                if (frameImpacts && frameImpacts.length > 0) {
                    sound.onImpacts(frameImpacts, state.preset);
                }

                readouts.update(physics.time, physics.stepTimeMs, physics.momentum);
                const e = physics.energy();
                const energySample = {
                    kinetic: e.kinetic,
                    potential_gravity: e.gravity,
                    potential_spring: e.spring,
                    total: e.total,
                };
                readouts.updateEnergy(energySample);
                energyHistory.push(energySample);
                if (energyHistory.length > 160) energyHistory.shift();
                drawEnergyHistory(energyChart, energyHistory);

                // Encoding builds the frame's scene, which may add meshes (a
                // cloth's first frame), so upload new ones after it.
                const commands = physics.encode(canvas.width, canvas.height);
                meshes.sync(physics);
                const paced = soft || commands.length > 2000;
                if (paced && readySent && typeof executor.executePaced === 'function') {
                    await yieldTurn();
                    await executor.executePaced(commands);
                } else {
                    executor.execute(commands, canvas.width, canvas.height);
                }

                if (state.preset === 'double_pendulum') {
                    readouts.updateChaosAngle(computeDoublePendulumLogDiff(physics.positions()));
                } else {
                    readouts.updateChaosAngle(null);
                }
                if (state.preset === 'tennis_racket' && typeof physics.tennisRacketFlipInterval === 'function') {
                    readouts.updateFlipInterval?.(formatTennisRacketReadout(physics.tennisRacketFlipInterval()));
                } else {
                    readouts.updateFlipInterval?.(null);
                }
                if (state.preset === 'hanging_chain' && typeof physics.hangingChainPeriod === 'function') {
                    readouts.updateChainPeriod?.(formatHangingChainReadout(physics.hangingChainPeriod()));
                } else {
                    readouts.updateChainPeriod?.(null);
                }
                if (!readySent) {
                    readySent = true;
                    onFirstFrame?.();
                    if (typeof document !== 'undefined' && document.body?.dataset) {
                        document.body.dataset.ready = 'true';
                    }
                }
                if (paced && executor.gl) {
                    await flushAndAwaitFence(executor.gl);
                }
            }
            if (soft) {
                await yieldTurn();
            }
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
