#version 300 es
// Per-node moving-object velocity overlay (Program::Velocity, paired with mesh.vert):
// tests fragment depth against the scene's 24-bit depth buffer and writes exact
// screen-space UV displacement (rg) and linear eye depth (b) into VELOCITY_TARGET.
precision highp float;

uniform mat4 u_viewProj;
uniform mat4 u_reproject;     // prev_vp * prev_model * inv_curr_model
uniform vec4 u_cameraDof;     // xy: TAA Halton jitter (render px), z: proj_a, w: proj_b
uniform vec4 u_cameraMotion;  // z: per-node velocity_scale
uniform vec4 u_pass;          // zw: 1 / render size
uniform sampler2D u_src2;     // SCENE_TARGET depth

in vec3 v_world;

out vec4 o_color;

float linear_depth(float d) {
  float z_ndc = d * 2.0 - 1.0;
  return max(u_cameraDof.w / (z_ndc + u_cameraDof.z), 0.01);
}

void main() {
  vec2 uv = gl_FragCoord.xy * u_pass.zw;
  float sceneDepth = texture(u_src2, uv).r;
  if (gl_FragCoord.z > sceneDepth + 2.5e-4) discard;

  vec4 currClip = u_viewProj * vec4(v_world, 1.0);
  vec4 prevClip = u_reproject * vec4(v_world, 1.0);
  // Cancel this frame's Halton sub-pixel jitter (baked into u_viewProj so
  // rasterization matches SCENE_TARGET depth) against unjittered u_reproject.
  vec2 currUv = currClip.xy / currClip.w * 0.5 + 0.5 - u_cameraDof.xy * u_pass.zw;
  vec2 prevUv = prevClip.xy / prevClip.w * 0.5 + 0.5;
  float scale = u_cameraMotion.z > 0.0 ? u_cameraMotion.z : 1.0;
  vec2 vel = (currUv - prevUv) * scale;
  o_color = vec4(vel, linear_depth(gl_FragCoord.z), 1.0);
}
