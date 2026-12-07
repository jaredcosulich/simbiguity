export const $ = (id) => document.getElementById(id);

export const stringFromWasm = (w) => {
    const ptr = w.circuits_view_out_ptr();
    const len = w.circuits_view_out_len();
    return new TextDecoder().decode(new Uint8Array(w.memory.buffer, ptr, len));
};