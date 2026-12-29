export function parseState(hash) {
    const params = new URLSearchParams(hash.replace('#', '?'));
    const wind = parseFloat(params.get('wind'));
    const t = parseFloat(params.get('t'));
    const angle = parseFloat(params.get('angle'));
    const speed = parseFloat(params.get('speed'));
    return {
        preset: params.get('preset') || 'pendulum',
        integrator: params.get('integrator') || 'verlet',
        timeScale: parseFloat(params.get('timeScale')) || 1.0,
        restitution: parseFloat(params.get('restitution')) || 0.8,
        friction: parseFloat(params.get('friction')) || 0.5,
        // Breeze through cloth presets, m/s; null keeps the preset's own.
        wind: Number.isFinite(wind) ? wind : null,
        // Fixed simulation time in seconds for deterministic snapshots; null runs live.
        t: Number.isFinite(t) && t >= 0 ? t : null,
        // Pendulum release amplitude in degrees from straight down; null uses preset default (90°).
        angle: Number.isFinite(angle) ? angle : null,
        // Newton's cradle striker initial speed in m/s; null uses preset default (1 m/s).
        speed: Number.isFinite(speed) && speed > 0 ? speed : null,
    };
}

export function formatState(state) {
    let out = `preset=${state.preset}&integrator=${state.integrator}&timeScale=${state.timeScale}&restitution=${state.restitution}&friction=${state.friction}`;
    if (state.angle !== null && state.angle !== undefined) out += `&angle=${state.angle}`;
    if (state.speed !== null && state.speed !== undefined) out += `&speed=${state.speed}`;
    if (state.t !== null && state.t !== undefined) out += `&t=${state.t}`;
    if (state.wind !== null && state.wind !== undefined) out += `&wind=${state.wind}`;
    return out;
}

/**
 * Whether going from `previous` to `next` changed the breeze and nothing
 * else. A new breeze is an input to the running scene, not a new scene, so
 * the curtain starts swaying from wherever it hangs instead of restarting.
 */
export function onlyWindChanged(previous, next) {
    return previous.wind !== next.wind &&
        formatState({ ...previous, wind: null }) === formatState({ ...next, wind: null });
}
