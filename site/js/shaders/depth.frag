#version 300 es
// Shadow-map pass (Program::Depth & Program::InstancedDepth): each fragment
// stores how far it is from the light, in metres, with optional alpha-cutout
// discard (`u_foliage.x > 0`) for dappled leaf-card shadows.
// See crates/simbiguity-render/src/shadow.rs.
//
//   bulb, lamp:  distance from the light's position
//   sun:         distance along its rays (-dot with the direction toward it)
precision highp float;

uniform vec4 u_shadowLight;  // xyz position and w = 1, or direction toward the sun and w = 0
uniform sampler2D u_albedoMap;
uniform vec4 u_uvScale;
uniform vec4 u_triplanar;
uniform vec4 u_foliage;      // x = alpha_cutoff (>0 enables alpha-cutout shadow discard)

in vec3 v_world;
in vec2 v_uv;

layout(location = 0) out vec4 o_depth;
// Required by WebGL2 when drawing into a scene-format target (THICKNESS_TARGET)
// whose drawBuffers enable COLOR_ATTACHMENT1; ignored on single-attachment shadow maps.
layout(location = 1) out vec4 o_unused;

void main() {
  if (u_foliage.x > 0.0) {
    vec2 uv = v_uv * u_uvScale.xy + u_triplanar.xy;
    if (texture(u_albedoMap, uv).a < u_foliage.x) discard;
  }
  float d = u_shadowLight.w > 0.5
    ? length(v_world - u_shadowLight.xyz)
    : -dot(v_world, u_shadowLight.xyz);
  o_depth = vec4(d, 0.0, 0.0, 1.0);
  o_unused = vec4(0.0);
}
