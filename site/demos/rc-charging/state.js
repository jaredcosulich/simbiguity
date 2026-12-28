/** The presets a hash can name, most specific first; "rc" when it names none. */
const PRESETS = ["recharge", "torch", "lc"];

/** Which preset a set of hash tokens asks for: the first of PRESETS present, else "rc". */
export function presetFromTokens(tokens) {
    return PRESETS.find((p) => tokens.has(p)) ?? "rc";
}

/** Optional `t=<seconds>` token in a URL hash for deterministic fixed-time captures, or null. */
export function fixedTimeFromHash(hash) {
    const tokens = hash.replace(/^#/, "").split("&").filter(Boolean);
    for (const token of tokens) {
        if (token.startsWith("t=")) {
            const seconds = Number(token.slice(2));
            if (Number.isFinite(seconds) && seconds >= 0) return seconds;
        }
    }
    return null;
}

/** Advances a cell preset deterministically to `fixedTime` seconds in ~30 s chunks (or one 1 s step at `0`), returning the step sizes applied. */
export function stepToFixedTime(stepOnce, fixedTime) {
    if (fixedTime === 0) {
        stepOnce(1);
        return [1];
    }
    const chunk = 30;
    const steps = Math.max(1, Math.round(fixedTime / chunk));
    const stepDt = fixedTime / steps;
    const applied = [];
    for (let i = 0; i < steps; i++) {
        stepOnce(stepDt);
        applied.push(stepDt);
    }
    return applied;
}

export function stateFromHash(hash) {
    const tokens = new Set(hash.replace(/^#/, "").split("&").filter(Boolean));
    return {
        preset: presetFromTokens(tokens),
        integrator: tokens.has("trap") ? 1 : 0,
        closed: true
    };
}

export function hashFromState({ preset, integrator }) {
    const parts = [];
    if (preset === "lc") parts.push("lc");
    if (preset === "torch") parts.push("torch");
    if (preset === "recharge") parts.push("recharge");
    if (integrator === 1) parts.push("trap");
    return parts.length ? `#${parts.join("&")}` : "";
}