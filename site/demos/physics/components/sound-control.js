/**
 * The Sound toggle and material caption for the Physics page controls panel.
 *
 * Balls on the Physics page are modelled acoustically as steel striking either
 * steel (ball–ball) or an oak floor (ball–floor); the caption states that once.
 */

/** Markup placed inside the physics controls panel. */
export const SOUND_HTML = `
      <button id="sound-btn" type="button" aria-pressed="false">Sound</button>
      <p id="sound-caption" class="sound-caption">Steel balls on an oak floor — sound off.</p>`;

/** Button label for the current sound enabled state. */
export function soundButtonLabel(enabled) {
  return enabled ? "Sound: On" : "Sound";
}

/** Material and status caption shown below the Sound button. */
export function soundCaptionText(enabled) {
  return enabled
    ? "Steel balls on an oak floor — Hertz impact sound on."
    : "Steel balls on an oak floor — sound off.";
}

/**
 * Wires the Sound button and caption inside `container` (holding `SOUND_HTML`).
 * Returns `{ sync(enabled) }` to reflect the controller's active state.
 */
export function bindSoundControl(container, onSound = null) {
  const btn = container.querySelector("#sound-btn");
  const caption = container.querySelector("#sound-caption");
  if (btn && onSound) btn.onclick = onSound;
  const sync = (enabled) => {
    const active = Boolean(enabled);
    if (btn) {
      btn.setAttribute("aria-pressed", String(active));
      btn.textContent = soundButtonLabel(active);
    }
    if (caption) {
      caption.textContent = soundCaptionText(active);
    }
  };
  sync(false);
  return { sync };
}

/**
 * Sound toggle + material caption as an isolated sub-component.
 * Returns `{ container, sync }`.
 */
export function SoundControl(onSound = null) {
  const container = document.createElement("div");
  container.className = "sound-control";
  container.innerHTML = SOUND_HTML;
  return { container, ...bindSoundControl(container, onSound) };
}
