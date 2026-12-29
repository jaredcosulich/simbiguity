/**
 * Encodes `shareCode` into WASM memory and loads it into puzzle `handle`.
 * Returns `{ ok: true }` on success or `{ ok: false, error }` with the bridge's
 * error string on failure.
 */
export function applyShareCode(w, handle, shareCode) {
  const encoder = new TextEncoder();
  const codeEncoded = encoder.encode(`${shareCode}\0`);
  const codePtr = w.circuits_view_mem_alloc(codeEncoded.length);
  new Uint8Array(w.memory.buffer, codePtr, codeEncoded.length).set(codeEncoded);

  const res = w.circuits_view_puzzle_load_share(handle, codePtr);
  w.circuits_view_mem_free(codePtr, codeEncoded.length);

  if (res < 0) {
    const ptr = w.circuits_view_last_error_ptr();
    const len = w.circuits_view_last_error_len();
    const error = new TextDecoder().decode(new Uint8Array(w.memory.buffer, ptr, len));
    return { ok: false, error };
  }
  return { ok: true, error: null };
}

/**
 * Uploads all geometry buffers owned by `view` to the WebGL2 executor and
 * returns the list of uploaded mesh ids.
 */
export function uploadViewMeshes(view, exec) {
  if (!view) return [];
  const uploadedIds = [];
  for (const m of view.meshes()) {
    exec.uploadMesh(m.id, m.vertices, m.indices);
    uploadedIds.push(m.id);
  }
  return uploadedIds;
}
