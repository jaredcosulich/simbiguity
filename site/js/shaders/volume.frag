#version 300 es
// Volume rendering by ray-marching: smoke, steam and fog from a 3D grid of
// densities (the `u_volume` texture, one value per cell).
//
// The program is drawn on a unit cube whose `u_model` (a pure scale plus a
// translation) stretches it over the volume's box in the world, so every
// pixel the box covers runs this shader once. For that pixel we follow the
// ray from the eye through the box, stepping through it in equal steps and
// reading the density at each step.
//
// Light passing through smoke is absorbed and scattered away a little at a
// time. Over a short step `ds` through smoke of extinction `sigma` (how much
// is lost per metre) the fraction that survives is exp(-sigma * ds): the
// Beer–Lambert law. Multiplying those fractions step by step from the front
// gives the transmittance T, the share of the background still visible. What
// the smoke takes away at a step it replaces with its own colour, weighted by
// how much of the ray was still unblocked when it got there. In the end the
// smoke covers 1 - T of the pixel, which becomes alpha, and ordinary alpha
// blending lays it over the scene behind.
precision highp float;
precision highp sampler3D;

uniform sampler3D u_volume;
uniform mat4 u_model;
uniform vec4 u_eye;
uniform vec4 u_color;
// Extinction per metre of a cell of density 1.
uniform float u_scale;

in vec3 v_world;

layout(location = 0) out vec4 o_color;
layout(location = 1) out vec4 o_emissive;
// A GI scene target's surface and indirect images (pipeline.rs): adds
// nothing (zero alpha under any blend).
layout(location = 2) out vec4 o_surface;
layout(location = 3) out vec4 o_indirect;

// Upper bound on ray-march steps; the active step count comes from `u_eye.w`
// (`clamp(round(1.5 * max_axis_cells), 64, 320)`), defaulting to 64.
const int MAX_STEPS = 320;

void main() {
  vec3 centre = u_model[3].xyz;
  vec3 size = vec3(u_model[0][0], u_model[1][1], u_model[2][2]);
  vec3 boxMin = centre - 0.5 * size;
  vec3 boxMax = centre + 0.5 * size;

  vec3 eye = u_eye.xyz;
  vec3 dir = normalize(v_world - eye);
  // A ray parallel to a face divides by zero below; nudge it off zero.
  vec3 safe = mix(dir, vec3(1e-6), lessThan(abs(dir), vec3(1e-6)));
  vec3 inv = 1.0 / safe;

  // Slab test: the ray is inside the box where it is between both planes of
  // x, of y and of z at once, from the latest entry to the earliest exit.
  vec3 t0 = (boxMin - eye) * inv;
  vec3 t1 = (boxMax - eye) * inv;
  vec3 tLo = min(t0, t1);
  vec3 tHi = max(t0, t1);
  float tNear = max(max(tLo.x, tLo.y), tLo.z);
  float tFar = min(min(tHi.x, tHi.y), tHi.z);
  // Start at the eye if it is inside the box.
  float tStart = max(tNear, 0.0);
  if (tFar <= tStart) discard;

  float rawSteps = u_eye.w >= 2.0 ? u_eye.w : 64.0;
  int steps = clamp(int(floor(rawSteps + 0.5)), 64, MAX_STEPS);
  float ds = (tFar - tStart) / float(steps);
  float transmittance = 1.0;
  vec3 accum = vec3(0.0);
  for (int i = 0; i < MAX_STEPS; i++) {
    if (i >= steps) break;
    // Sample at the middle of each step.
    vec3 p = eye + dir * (tStart + (float(i) + 0.5) * ds);
    vec4 sampleVal = texture(u_volume, (p - boxMin) / size);
    float density = sampleVal.r;
    float shade = sampleVal.b > 0.0 ? (0.22 + 0.88 * sampleVal.b) : 1.0;
    float sigma = density * u_scale;
    float absorbed = 1.0 - exp(-sigma * ds);
    accum += transmittance * absorbed * u_color.rgb * shade;
    transmittance *= 1.0 - absorbed;
  }

  float alpha = 1.0 - transmittance;
  if (alpha < 0.002) discard;
  // accum is colour already weighted by coverage; divide it back out because
  // the alpha blend multiplies by alpha again.
  o_color = vec4(accum / max(alpha, 1e-4), alpha * u_color.a);
  o_emissive = vec4(0.0, 0.0, 0.0, 0.0);
  o_surface = vec4(0.0);
  o_indirect = vec4(0.0);
}
