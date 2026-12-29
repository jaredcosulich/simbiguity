export function parseHashParams(hash) {
    const raw = typeof hash === "string" && hash.startsWith("#") ? hash.slice(1) : (hash || "");
    const params = new URLSearchParams(raw);
    return {
        level: params.get("level") || "1",
        shareCode: params.get("s"),
        swap: params.get("swap") === "1",
    };
}

export function handleHash(currentLevel, loadLevelCallback) {
    const { level: lvl, shareCode: s, swap } = parseHashParams(window.location.hash);
    if (lvl !== currentLevel || s || swap) {
        loadLevelCallback(lvl, s, swap);
    } else {
        loadLevelCallback(lvl, null, false);
    }
}
