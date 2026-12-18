#version 300 es
// Ground-truth ambient occlusion: how much of each pixel's surroundings
// is open sky rather than nearby surface, from the scene's depth alone.
//
// A port of crates/simbiguity-render/src/screen_gi.rs (`gtao_slice`),
// where the formula is documented and checked against the exact integral.
// For a few lines (slices) across the screen through the pixel, step
// outward on both sides and keep the highest nearby point on each: the
// horizons h1 and h2. Light from below a horizon is blocked; the visible
// cosine-weighted fraction between them has a closed form.
precision highp float;

const float PI = 3.14159265358979;
const int SLICES = 3;
const int STEPS = 6;

uniform sampler2D u_src2;   // the scene's depth
uniform mat4 u_invViewProj; // clip -> world
uniform mat4 u_viewProj;    // world -> clip
uniform vec4 u_eye;
uniform vec4 u_gi;          // y: search radius, metres
uniform vec4 u_pass;        // zw: one pixel in uv

out vec4 o_color;

vec3 world_at(vec2 uv) {
  float depth = textureLod(u_src2, uv, 0.0).r;
  vec4 w = u_invViewProj * vec4(uv * 2.0 - 1.0, depth * 2.0 - 1.0, 1.0);
  return w.xyz / w.w;
}

// The surface's normal from its neighbours' positions, taking the nearer
// neighbour on each axis so an edge does not bend it.
vec3 normal_at(vec2 uv, vec3 p) {
  vec2 px = u_pass.zw;
  vec3 r = world_at(uv + vec2(px.x, 0.0)) - p;
  vec3 l = p - world_at(uv - vec2(px.x, 0.0));
  vec3 u = world_at(uv + vec2(0.0, px.y)) - p;
  vec3 d = p - world_at(uv - vec2(0.0, px.y));
  vec3 n = normalize(cross(dot(r, r) < dot(l, l) ? r : l, dot(u, u) < dot(d, d) ? u : d));
  return dot(n, u_eye.xyz - p) < 0.0 ? -n : n;
}

// screen_gi.rs `gtao_slice`, before the projected-normal weight.
float slice(float h1, float h2, float n) {
  h1 = n + max(h1 - n, -0.5 * PI);
  h2 = n + min(h2 - n, 0.5 * PI);
  float cn = cos(n);
  float sn = sin(n);
  return 0.25 * (-cos(2.0 * h1 - n) + cn + 2.0 * h1 * sn) + 0.25 * (-cos(2.0 * h2 - n) + cn + 2.0 * h2 * sn);
}

void main() {
  vec2 uv = gl_FragCoord.xy * u_pass.zw;
  float depth = textureLod(u_src2, uv, 0.0).r;
  float radius = u_gi.y;
  if (depth >= 1.0 || radius <= 0.0) {
    o_color = vec4(1.0, 0.0, 0.0, 0.0);
    return;
  }
  vec3 p = world_at(uv);
  vec3 n = normal_at(uv, p);
  vec3 v = normalize(u_eye.xyz - p);

  // The screen's right and up, as world directions at this depth, and the
  // radius in pixels.
  vec4 c = u_viewProj * vec4(p, 1.0);
  vec3 ndc = c.xyz / c.w;
  vec4 wx = u_invViewProj * vec4(ndc.xy + vec2(2.0 * u_pass.z, 0.0), ndc.z, 1.0);
  vec4 wy = u_invViewProj * vec4(ndc.xy + vec2(0.0, 2.0 * u_pass.w), ndc.z, 1.0);
  vec3 right = normalize(wx.xyz / wx.w - p);
  vec3 up = normalize(wy.xyz / wy.w - p);
  vec4 cr = u_viewProj * vec4(p + right * radius, 1.0);
  float pixels = min(length((cr.xy / cr.w - ndc.xy) * 0.5 / u_pass.zw), 96.0);
  if (pixels < 1.0) {
    o_color = vec4(1.0, n.x, n.y, n.z);
    return;
  }

  // A per-pixel turn, so neighbours sample between each other's slices.
  float noise = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715))));
  float visible = 0.0;
  vec3 bent = vec3(0.0);
  for (int s = 0; s < SLICES; s++) {
    float phi = (float(s) + noise) * PI / float(SLICES);
    vec2 dir = vec2(cos(phi), sin(phi));
    vec3 across = dir.x * right + dir.y * up;
    vec3 side = normalize(across - v * dot(across, v));
    vec3 axis = cross(side, v);
    vec3 np = n - axis * dot(n, axis);
    float nlen = length(np);
    float nangle = nlen > 1e-5 ? sign(dot(np, side)) * acos(clamp(dot(np / nlen, v), -1.0, 1.0)) : 0.0;
    float cos1 = -1.0;
    float cos2 = -1.0;
    for (int j = 0; j < STEPS; j++) {
      float t = (float(j) + fract(noise + 0.618034 * float(j)) + 0.25) / float(STEPS);
      vec2 o = dir * t * pixels * u_pass.zw;
      for (int k = 0; k < 2; k++) {
        vec3 h = world_at(uv + (k == 0 ? o : -o)) - p;
        float dl = length(h);
        if (dl < 1e-5) continue;
        // Fade out what lies near the edge of the radius, so the search
        // range does not show as a hard ring.
        float fade = clamp(dl / radius * 2.0 - 1.0, 0.0, 1.0);
        float ch = mix(dot(h / dl, v), -1.0, fade * fade);
        if (k == 0) cos2 = max(cos2, ch); else cos1 = max(cos1, ch);
      }
    }
    float h1 = -acos(clamp(cos1, -1.0, 1.0));
    float h2 = acos(clamp(cos2, -1.0, 1.0));
    visible += nlen * slice(h1, h2, nangle);
    float ch1 = nangle + max(h1 - nangle, -0.5 * PI);
    float ch2 = nangle + min(h2 - nangle, 0.5 * PI);
    float bAngle = 0.5 * (ch1 + ch2);
    bent += nlen * (sin(bAngle) * side + cos(bAngle) * v);
  }
  float ao = clamp(visible / float(SLICES), 0.0, 1.0);
  vec3 bn = dot(bent, bent) > 1e-8 ? normalize(bent) : n;
  o_color = vec4(ao, bn.x, bn.y, bn.z);
}
