/** The presets a hash can name, most specific first; "rc" when it names none. */
const PRESETS = ["torch", "lc"];

/** Which preset a set of hash tokens asks for: the first of PRESETS present, else "rc". */
export function presetFromTokens(tokens) {
    return PRESETS.find((p) => tokens.has(p)) ?? "rc";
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
    if (integrator === 1) parts.push("trap");
    return parts.length ? `#${parts.join("&")}` : "";
}