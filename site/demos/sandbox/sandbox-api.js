import { loadCircuitsView } from "../../js/engines/circuits-view.js";

export class Sandbox {
  static async load(url) {
    const { bridge } = await loadCircuitsView(url);
    return new Sandbox(bridge.exports);
  }

  constructor(w) {
    this.w = w;
    this.handle = w.circuits_view_sandbox_new();
    this.xPtr = w.circuits_view_mem_alloc(4);
    this.zPtr = w.circuits_view_mem_alloc(4);
    this.v1Ptr = w.circuits_view_mem_alloc(8);
    this.voltagePtr = w.circuits_view_mem_alloc(8);
    this.currentPtr = w.circuits_view_mem_alloc(8);
  }

  destroy() {
    this.w.circuits_view_mem_free(this.xPtr, 4);
    this.w.circuits_view_mem_free(this.zPtr, 4);
    this.w.circuits_view_mem_free(this.v1Ptr, 8);
    this.w.circuits_view_mem_free(this.voltagePtr, 8);
    this.w.circuits_view_mem_free(this.currentPtr, 8);
  }

  place(kind, bx, bz, rot) {
    this.w.circuits_view_sandbox_place(this.handle, kind, bx, bz, rot);
  }

  remove(bx, bz) {
    this.w.circuits_view_sandbox_remove(this.handle, bx, bz);
  }

  setValue(bx, bz, val) {
    this.w.circuits_view_sandbox_set_value(this.handle, bx, bz, val);
  }

  undo() {
    this.w.circuits_view_sandbox_undo(this.handle);
  }

  redo() {
    this.w.circuits_view_sandbox_redo(this.handle);
  }

  reset() {
    this.w.circuits_view_sandbox_reset(this.handle);
  }

  issueText() {
    const ptr = this.w.circuits_view_sandbox_issue_text(this.handle);
    if (ptr <= 0) return "";
    return this._readString(ptr);
  }

  share() {
    const ptr = this.w.circuits_view_sandbox_share(this.handle);
    if (ptr <= 0) return "";
    return this._readString(ptr);
  }

  _readString(ptr) {
    const mem = new Uint8Array(this.w.memory.buffer);
    let len = 0;
    while (mem[ptr + len] !== 0) len++;
    const str = new TextDecoder().decode(mem.subarray(ptr, ptr + len));
    this.w.circuits_view_mem_free(ptr, len + 1);
    return str;
  }

  pickCell(x, y, w, h) {
    this.w.circuits_view_sandbox_pick_cell(this.handle, x, y, w, h, this.xPtr, this.zPtr);
    const mem = new Int32Array(this.w.memory.buffer);
    return {
      bx: mem[this.xPtr / 4],
      bz: mem[this.zPtr / 4]
    };
  }

  partCell(cidPlus1) {
    const ok = this.w.circuits_view_sandbox_part_cell(this.handle, cidPlus1, this.xPtr, this.zPtr);
    if (ok <= 0) return null;
    const mem = new Int32Array(this.w.memory.buffer);
    return {
      bx: mem[this.xPtr / 4],
      bz: mem[this.zPtr / 4]
    };
  }

  partInfo(cidPlus1) {
    const kind = this.w.circuits_view_sandbox_part_info(this.handle, cidPlus1, this.v1Ptr, this.voltagePtr, this.currentPtr);
    if (kind <= 0) return null;
    const mem = new Float64Array(this.w.memory.buffer);
    return {
      kind,
      v1: mem[this.v1Ptr / 8],
      voltage: mem[this.voltagePtr / 8],
      current: mem[this.currentPtr / 8]
    };
  }

  probe(x, z) {
    if (this.w.sandbox_probe) {
      return this.w.sandbox_probe(this.handle, x, z);
    }
    return -1;
  }

  probeSamples(probeId) {
    if (!this.w.sandbox_probe_samples_len) return [];
    
    const len = this.w.sandbox_probe_samples_len(this.handle, probeId);
    if (len <= 0) return [];
    
    const ptr = this.w.sandbox_probe_samples_ptr(this.handle, probeId);
    const mem = new Float64Array(this.w.memory.buffer);
    const samples = [];
    for (let i = 0; i < len * 2; i += 2) {
      samples.push({ t: mem[(ptr / 8) + i], v: mem[(ptr / 8) + i + 1] });
    }
    return samples;
  }

  loadShare(code) {
    const bytes = new TextEncoder().encode(code + "\0");
    const ptr = this.w.circuits_view_mem_alloc(bytes.length);
    new Uint8Array(this.w.memory.buffer, ptr, bytes.length).set(bytes);
    this.w.circuits_view_sandbox_load_share(this.handle, ptr);
    this.w.circuits_view_mem_free(ptr, bytes.length);
  }
}
