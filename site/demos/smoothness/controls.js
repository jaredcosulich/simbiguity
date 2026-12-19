// controls.js — the Smoothness demo's switch panel: four on/off buttons
// (`data-toggle`) and the one-shot heavy-moment button (`#heavy`). The
// panel's markup is in index.html; this module syncs and binds it.

/** Shows `state` on the panel: each switch's pressed state, and the heavy button spent once used. */
export function syncControls(root, state) {
  for (const b of root.querySelectorAll("[data-toggle]")) {
    b.setAttribute("aria-pressed", String(Boolean(state[b.dataset.toggle])));
  }
  const heavy = root.querySelector("#heavy");
  if (heavy) heavy.disabled = Boolean(state.heavy);
}

/** Calls `onPress(key)` when a switch or the heavy button is pressed. */
export function bindControls(root, onPress) {
  for (const b of root.querySelectorAll("[data-toggle]")) {
    b.addEventListener("click", () => onPress(b.dataset.toggle));
  }
  const heavy = root.querySelector("#heavy");
  if (heavy) heavy.addEventListener("click", () => onPress("heavy"));
}

/** Syncs the `#scale` temporal-upscaler selector to `"auto"` or a numeric scale. */
export function syncScaleControl(root, scale) {
  const el = root.querySelector("#scale");
  if (!el) return;
  el.value = scale === "auto" ? "auto" : String(Number(scale.toFixed(2)));
}

/** Calls `onScale("auto" | number)` when the `#scale` selector changes. */
export function bindScaleControl(root, onScale) {
  const el = root.querySelector("#scale");
  if (!el) return;
  el.addEventListener("change", () => {
    const raw = el.value;
    if (raw === "auto") {
      onScale("auto");
      return;
    }
    const n = Number(raw);
    onScale(Number.isFinite(n) ? Math.max(0.5, Math.min(1, n)) : "auto");
  });
}
