// A thin wrapper over the simbiguity-colour-wasm exports
// (crates/simbiguity-colour-wasm). Every colour, number and word comes from
// Rust as JSON; this file only copies bytes out of WASM memory.

export async function loadColour(source) {
  const { instance } = await WebAssembly.instantiateStreaming(fetch(source), {});
  return instance.exports;
}

const utf8 = new TextDecoder();

export class Colour {
  constructor(w) {
    this.w = w;
  }

  read(len) {
    const { w } = this;
    if (len < 0) {
      throw new Error(utf8.decode(new Uint8Array(w.memory.buffer, w.colour_last_error_ptr(), w.colour_last_error_len())));
    }
    return JSON.parse(utf8.decode(new Uint8Array(w.memory.buffer, w.colour_text_ptr(), len)));
  }

  // A light is a black-body temperature in kelvin, or 0 for daylight (D65).
  metamerism(kelvin) { return this.read(this.w.colour_metamerism(kelvin)); }
  mixing(kelvin, steps) { return this.read(this.w.colour_mixing(kelvin, steps)); }
  blackbody(from, to, n) { return this.read(this.w.colour_blackbody(from, to, n)); }
  fading(amount, kelvin) { return this.read(this.w.colour_fading(amount, kelvin)); }
  palette(kelvin) { return this.read(this.w.colour_palette(kelvin)); }
}
