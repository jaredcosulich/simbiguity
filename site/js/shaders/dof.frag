#version 300 es
// Thin-lens depth of field (Jimenez 2014 style):
//   mode 0 (u_pass.x < 0.5): half-res prefilter — computes signed circle of
//     confusion in pixels from depth, focus distance and focal length, writing
//     (premultiplied rgb, signed CoC px).
//   mode 1 (u_pass.x < 1.5): half-res scatter-as-gather bokeh — 28-tap golden
//     spiral disc separated into near and far fields so sharp foreground does
//     not leak into blurred background while out-of-focus foreground bleeds
//     softly over sharper background.
//   mode 2 (u_pass.x >= 1.5): full-res composite — blends razor-sharp full-res
//     in-focus pixels seamlessly with the half-res bokeh layers.
precision highp float;

uniform sampler2D u_src0;
uniform sampler2D u_src1;
uniform sampler2D u_src2;
uniform vec4 u_pass;       // x: mode (0, 1, 2); zw: 1 / target size
uniform vec4 u_cameraDof;  // x: coc_scale_px, y: focus_m, z: proj_a, w: proj_b

out vec4 o_color;

const float MAX_COC_PX = 28.0;
const int BOKEH_TAPS = 12;
// Precomputed 12-tap Vogel spiral disc: (dx, dy, radius) — zero trig/sqrt in loop.
const vec3 BOKEH_DISC[12] = vec3[12](
  vec3( 0.204124,  0.000000, 0.204124), vec3(-0.260871,  0.239189, 0.353553),
  vec3( 0.039920, -0.454696, 0.456435), vec3( 0.399017,  0.362978, 0.540062),
  vec3(-0.607055, -0.078622, 0.612372), vec3( 0.498411, -0.458427, 0.677003),
  vec3(-0.102121,  0.728571, 0.735980), vec3(-0.487612, -0.622279, 0.790569),
  vec3( 0.832475,  0.123816, 0.841625), vec3(-0.722655,  0.523478, 0.890871),
  vec3( 0.227770, -0.906499, 0.934693), vec3( 0.519397,  0.829790, 0.978945)
);

float linear_depth(float d) {
  float z_ndc = d * 2.0 - 1.0;
  return max(u_cameraDof.w / (z_ndc + u_cameraDof.z), 0.01);
}

// Signed CoC diameter in full-resolution pixels: < 0 near, > 0 far, 0 in focus.
float signed_coc_px(float d) {
  float depth = linear_depth(d);
  float coc = u_cameraDof.x * (1.0 - u_cameraDof.y / depth);
  return clamp(coc, -MAX_COC_PX, MAX_COC_PX);
}

void main() {
  vec2 uv = gl_FragCoord.xy * u_pass.zw;

  if (u_pass.x < 0.5) {
    // Pass 0: half-res prefilter (bilinear colour + 2x2 near-preserving CoC).
    vec3 col = texture(u_src0, uv).rgb;
    vec2 o = 0.5 / vec2(textureSize(u_src2, 0));
    float c0 = signed_coc_px(texture(u_src2, uv + vec2(-o.x, -o.y)).r);
    float c1 = signed_coc_px(texture(u_src2, uv + vec2( o.x, -o.y)).r);
    float c2 = signed_coc_px(texture(u_src2, uv + vec2(-o.x,  o.y)).r);
    float c3 = signed_coc_px(texture(u_src2, uv + vec2( o.x,  o.y)).r);
    float minCoc = min(min(c0, c1), min(c2, c3));
    float coc = minCoc < -1.0 ? minCoc : (c0 + c1 + c2 + c3) * 0.25;
    o_color = vec4(col, coc);
    return;
  }

  if (u_pass.x < 1.5) {
    // Pass 1: half-res scatter-as-gather bokeh with separated near and far layers.
    vec4 center = texture(u_src0, uv);
    float centerCoc = center.a;
    // Radius in half-res texels: diameter / 2 (radius) / 2 (half-res) = 0.25 * coc.
    float maxR = MAX_COC_PX * 0.25;
    float centerR = abs(centerCoc) * 0.25;

    vec3 farCol = vec3(0.0);
    float farW = 0.0;
    vec3 nearCol = vec3(0.0);
    float nearW = 0.0;
    float nearCov = 0.0;

    if (centerCoc >= 0.0) {
      farCol += center.rgb;
      farW += 1.0;
    } else {
      nearCol += center.rgb;
      nearW += 1.0;
      nearCov += 1.0;
    }

    float gatherR = max(centerR, maxR * 0.55);
    if (abs(centerCoc) < 0.35) {
      vec2 probe = vec2(maxR * 0.45) * u_pass.zw;
      float nearProbe = min(
        min(texture(u_src0, clamp(uv + vec2(probe.x, 0.0), vec2(0.0), vec2(1.0))).a,
            texture(u_src0, clamp(uv - vec2(probe.x, 0.0), vec2(0.0), vec2(1.0))).a),
        min(texture(u_src0, clamp(uv + vec2(0.0, probe.y), vec2(0.0), vec2(1.0))).a,
            texture(u_src0, clamp(uv - vec2(0.0, probe.y), vec2(0.0), vec2(1.0))).a)
      );
      if (nearProbe >= -0.5) {
        o_color = vec4(center.rgb, 0.0);
        return;
      }
    }
    for (int i = 0; i < BOKEH_TAPS; i++) {
      vec3 disc = BOKEH_DISC[i];
      float rPx = disc.z * gatherR;
      vec2 offset = disc.xy * gatherR * u_pass.zw;
      vec4 tap = texture(u_src0, clamp(uv + offset, vec2(0.0), vec2(1.0)));
      float tapCoc = tap.a;

      if (tapCoc > 0.0 && centerCoc > 0.25) {
        float tapR = min(tapCoc, centerCoc) * 0.25;
        float w = smoothstep(rPx - 0.75, rPx + 0.75, tapR);
        farCol += tap.rgb * w;
        farW += w;
      }

      if (tapCoc < -0.5) {
        float tapR = -tapCoc * 0.25;
        float w = smoothstep(rPx - 0.75, rPx + 0.75, tapR);
        nearCol += tap.rgb * w;
        nearW += w;
        nearCov += w;
      }
    }

    vec3 farRgb = farW > 1e-4 ? farCol / farW : center.rgb;
    vec3 nearRgb = nearW > 1e-4 ? nearCol / nearW : center.rgb;
    float nearAlpha = clamp(nearCov / (float(BOKEH_TAPS) * 0.35), 0.0, 1.0);
    vec3 bokeh = mix(farRgb, nearRgb, nearAlpha);
    o_color = vec4(bokeh, nearAlpha);
    return;
  }

  // Pass 2: full-res composite — sharp in-focus pixels + smooth bokeh blend.
  vec3 sharp = texture(u_src0, uv).rgb;
  vec4 bokeh = texture(u_src1, uv);
  float coc = signed_coc_px(texture(u_src2, uv).r);
  float farAlpha = smoothstep(0.75, 3.0, abs(coc));
  float blend = clamp(max(farAlpha, bokeh.a), 0.0, 1.0);
  o_color = vec4(mix(sharp, bokeh.rgb, blend), 1.0);
}
