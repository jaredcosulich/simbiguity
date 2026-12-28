/**
 * *Gitanjali*, poem 27, by Rabindranath Tagore (1912), public domain.
 * Source: Project Gutenberg eBook #7164 (652 ASCII letters).
 */
export const GITANJALI_27 =
  "Light, oh where is the light? Kindle it with the burning fire of desire!\n" +
  "There is the lamp but never a flicker of a flame\u2014is such thy fate, my heart? Ah, death were better by far for thee!\n" +
  "Misery knocks at thy door, and her message is that thy lord is wakeful, and he calls thee to the love-tryst through the darkness of night.\n" +
  "The sky is overcast with clouds and the rain is ceaseless. I know not what this is that stirs in me\u2014I know not its meaning.\n" +
  "A moment's flash of lightning drags down a deeper gloom on my sight, and my heart gropes for the path to where the music of the night calls me.\n" +
  "Light, oh where is the light! Kindle it with the burning fire of desire! It thunders and the wind rushes screaming through the void. The night is black as a black stone. Let not the hours pass by in the dark. Kindle the lamp of love with thy life.";

/** Built-in presets for the Classical Ciphers demo. */
export const PRESETS = Object.freeze({
  caesar: Object.freeze({
    kind: "shift",
    shift: 3,
    key: "D",
    fillKey: true,
    mode: "decipher",
  }),
  break: Object.freeze({
    kind: "keyword",
    key: "FLAME",
    fillKey: false,
    mode: "break",
  }),
});

/**
 * Enciphers `GITANJALI_27` according to the named preset using the ciphers WASM
 * bridge, returning `""` if the bridge is absent or the preset is unknown.
 */
export function resolvePresetText(wasm, presetName) {
  if (!wasm || !presetName || !Object.hasOwn(PRESETS, presetName)) {
    return "";
  }
  const spec = PRESETS[presetName];
  if (spec.kind === "shift") {
    return wasm.encipher_shift(GITANJALI_27, spec.shift);
  }
  return wasm.encipher_keyword(GITANJALI_27, spec.key);
}

/**
 * Returns the active text for the current demo state: custom `state.text` if
 * non-empty, otherwise the enciphered passage for `state.preset`, or `""`.
 */
export function resolveActiveText(wasm, state) {
  if (state?.text) return state.text;
  if (state?.preset) return resolvePresetText(wasm, state.preset);
  return "";
}
