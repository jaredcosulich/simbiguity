export function parseState(hash) {
    const params = new URLSearchParams(hash.replace('#', '?'));
    const wind = parseFloat(params.get('wind'));
    return {
        preset: params.get('preset') || 'pendulum',
        integrator: params.get('integrator') || 'verlet',
        timeScale: parseFloat(params.get('timeScale')) || 1.0,
        restitution: parseFloat(params.get('restitution')) || 0.8,
        friction: parseFloat(params.get('friction')) || 0.5,
        // Breeze through cloth presets, m/s; null keeps the preset's own.
        wind: Number.isFinite(wind) ? wind : null,
    };
}

export function formatState(state) {
    const base = `preset=${state.preset}&integrator=${state.integrator}&timeScale=${state.timeScale}&restitution=${state.restitution}&friction=${state.friction}`;
    return state.wind === null || state.wind === undefined ? base : `${base}&wind=${state.wind}`;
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
