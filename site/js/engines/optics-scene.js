export function encodeBasinCode(basin = "pool") {
  return basin === "creek" || basin === 1 ? 1 : 0;
}

export function uploadCausticMeshes(wasm, bridge, handle, exec) {
  const count = wasm.optics_caustics_mesh_count(handle) >>> 0;
  for (let i = 0; i < count; i++) {
    const verts = bridge.f32(
      wasm.optics_caustics_mesh_vertices_ptr(handle, i),
      wasm.optics_caustics_mesh_vertices_len(handle, i),
    );
    const indices = bridge.u32(
      wasm.optics_caustics_mesh_indices_ptr(handle, i),
      wasm.optics_caustics_mesh_indices_len(handle, i),
    );
    const surfLen = wasm.optics_caustics_mesh_surface_len(handle, i) >>> 0;
    const surf = surfLen > 0
      ? bridge.f32(wasm.optics_caustics_mesh_surface_ptr(handle, i), surfLen)
      : null;
    exec.uploadMesh(i, verts, indices, surf);
  }
}

export function uploadCausticTextures(wasm, bridge, handle, exec, dynamicOnly = false) {
  const total = wasm.optics_caustics_texture_count(handle) >>> 0;
  const limit = dynamicOnly ? Math.min(2, total) : total;
  for (let i = 0; i < limit; i++) {
    if (exec.hasExternalTexture?.(i)) continue;
    const w = wasm.optics_caustics_texture_width(handle, i) >>> 0;
    const h = wasm.optics_caustics_texture_height(handle, i) >>> 0;
    const srgb = (wasm.optics_caustics_texture_srgb(handle, i) >>> 0) !== 0;
    const pixels = bridge.u8(
      wasm.optics_caustics_texture_ptr(handle, i),
      wasm.optics_caustics_texture_len(handle, i),
    );
    exec.uploadTexture(i, w, h, pixels, srgb);
  }
}

export function renderCausticFrame(wasm, bridge, handle, width, height) {
  bridge.check(wasm.optics_caustics_render_frame(handle, width, height));
  return bridge.u32(
    wasm.optics_caustics_cmd_ptr(handle),
    wasm.optics_caustics_cmd_len(handle),
  );
}
