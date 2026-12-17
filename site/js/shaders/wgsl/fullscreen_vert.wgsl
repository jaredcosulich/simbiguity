// Fullscreen triangle vertex shader requiring no VBO (WGSL port of fullscreen.vert).
@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> @builtin(position) vec4<f32> {
  let x = -1.0 + f32((vid & 1u) << 2u);
  let y = -1.0 + f32((vid & 2u) << 1u);
  return vec4<f32>(x, y, 0.0, 1.0);
}
