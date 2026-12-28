import { PRESETS } from "./passages.js";

const VALID_MODES = new Set(["encipher", "decipher", "break"]);

/** Normalizes a preset name to a known preset key, or `""` for unknown/none. */
export function normalizePreset(name) {
  return typeof name === "string" && Object.hasOwn(PRESETS, name) ? name : "";
}

/**
 * Parses a URL hash into a plain ciphers state object.
 *
 * - An empty hash (`""` or `"#"`) opens on the `"break"` preset.
 * - An unknown `preset` falls back to `""` (none).
 * - Covers `mode`, `key`, `testKey`, `text`, `lettersOnly`, and `preset`.
 */
export function stateFromHash(hash) {
  const raw = String(hash ?? "").replace(/^#/, "");
  if (!raw) {
    return {
      mode: "break",
      key: "",
      testKey: "",
      text: "",
      lettersOnly: false,
      preset: "break",
    };
  }

  const params = new URLSearchParams(raw);
  const preset = normalizePreset(params.get("preset"));
  const presetSpec = preset ? PRESETS[preset] : null;
  const rawMode = params.get("mode");
  const mode = rawMode && VALID_MODES.has(rawMode)
    ? rawMode
    : (presetSpec ? presetSpec.mode : "encipher");
  const defaultKey = presetSpec && presetSpec.fillKey ? presetSpec.key : "";

  return {
    mode,
    key: params.has("key") ? (params.get("key") ?? "") : defaultKey,
    testKey: params.get("testKey") ?? "",
    text: params.get("text") ?? "",
    lettersOnly: params.get("lettersOnly") === "true",
    preset,
  };
}

/**
 * Serializes a ciphers state object into a URL hash string.
 *
 * Always includes `mode` so an empty custom text stays distinct from a bare
 * landing URL (which opens on the `"break"` preset).
 */
export function hashFromState(state) {
  const params = new URLSearchParams();
  const preset = normalizePreset(state?.preset);
  const presetSpec = preset ? PRESETS[preset] : null;
  const rawMode = state?.mode;
  const mode = rawMode && VALID_MODES.has(rawMode)
    ? rawMode
    : (presetSpec ? presetSpec.mode : "encipher");

  params.set("mode", mode);
  if (preset) params.set("preset", preset);
  if (state?.key) params.set("key", state.key);
  if (state?.testKey) params.set("testKey", state.testKey);
  if (state?.text) params.set("text", state.text);
  if (state?.lettersOnly) params.set("lettersOnly", "true");

  return "#" + params.toString();
}
