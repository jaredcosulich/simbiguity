#version 300 es
// Shadow-map pass (Program::Depth): each fragment stores how far it is from
// the light, in metres, and nothing else. See crates/simbiguity-render/src/shadow.rs.
//
//   bulb, lamp:  distance from the light's position
//   sun:         distance along its rays (-dot with the direction toward it)
precision highp float;

uniform vec4 u_shadowLight;  // xyz position and w = 1, or direction toward the sun and w = 0

in vec3 v_world;

layout(location = 0) out vec4 o_depth;

void main() {
  float d = u_shadowLight.w > 0.5
    ? length(v_world - u_shadowLight.xyz)
    : -dot(v_world, u_shadowLight.xyz);
  o_depth = vec4(d, 0.0, 0.0, 1.0);
}
