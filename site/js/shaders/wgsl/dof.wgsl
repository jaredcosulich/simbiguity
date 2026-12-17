// Thin-lens depth of field pass (WGSL port of dof.frag).
@group(1) @binding(0) var t_src0: texture_2d<f32>;
@group(1) @binding(1) var t_src1: texture_2d<f32>;
@group(1) @binding(2) var t_src2: texture_2d<f32>;

const MAX_COC_PX: f32 = 28.0;
const BOKEH_TAPS: i32 = 12;
const BOKEH_DISC = array<vec3<f32>, 12>(
  vec3<f32>( 0.204124,  0.000000, 0.204124), vec3<f32>(-0.260871,  0.239189, 0.353553),
  vec3<f32>( 0.039920, -0.454696, 0.456435), vec3<f32>( 0.399017,  0.362978, 0.540062),
  vec3<f32>(-0.607055, -0.078622, 0.612372), vec3<f32>( 0.498411, -0.458427, 0.677003),
  vec3<f32>(-0.102121,  0.728571, 0.735980), vec3<f32>(-0.487612, -0.622279, 0.790569),
  vec3<f32>( 0.832475,  0.123816, 0.841625), vec3<f32>(-0.722655,  0.523478, 0.890871),
  vec3<f32>( 0.227770, -0.906499, 0.934693), vec3<f32>( 0.519397,  0.829790, 0.978945),
);

fn linear_depth(d: f32) -> f32 {
  let z_ndc = d * 2.0 - 1.0;
  return max(u.u_cameraDof.w / (z_ndc + u.u_cameraDof.z), 0.01);
}

fn signed_coc_px(d: f32) -> f32 {
  let depth = linear_depth(d);
  let coc = u.u_cameraDof.x * (1.0 - u.u_cameraDof.y / depth);
  return clamp(coc, -MAX_COC_PX, MAX_COC_PX);
}

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
  let uv = pos.xy * u.u_pass.zw;

  if (u.u_pass.x < 0.5) {
    let col = textureSampleLevel(t_src0, s_linear_clamp, uv, 0.0).rgb;
    let o = 0.5 / vec2<f32>(textureDimensions(t_src2));
    let c0 = signed_coc_px(textureSampleLevel(t_src2, s_nearest_clamp, uv + vec2<f32>(-o.x, -o.y), 0.0).r);
    let c1 = signed_coc_px(textureSampleLevel(t_src2, s_nearest_clamp, uv + vec2<f32>( o.x, -o.y), 0.0).r);
    let c2 = signed_coc_px(textureSampleLevel(t_src2, s_nearest_clamp, uv + vec2<f32>(-o.x,  o.y), 0.0).r);
    let c3 = signed_coc_px(textureSampleLevel(t_src2, s_nearest_clamp, uv + vec2<f32>( o.x,  o.y), 0.0).r);
    let minCoc = min(min(c0, c1), min(c2, c3));
    let coc = select((c0 + c1 + c2 + c3) * 0.25, minCoc, minCoc < -1.0);
    return vec4<f32>(col, coc);
  }

  if (u.u_pass.x < 1.5) {
    let center = textureSampleLevel(t_src0, s_linear_clamp, uv, 0.0);
    let centerCoc = center.a;
    let maxR = MAX_COC_PX * 0.25;
    let centerR = abs(centerCoc) * 0.25;

    var farCol = vec3<f32>(0.0);
    var farW = 0.0;
    var nearCol = vec3<f32>(0.0);
    var nearW = 0.0;
    var nearCov = 0.0;

    if (centerCoc >= 0.0) {
      farCol += center.rgb;
      farW += 1.0;
    } else {
      nearCol += center.rgb;
      nearW += 1.0;
      nearCov += 1.0;
    }

    let gatherR = max(centerR, maxR * 0.55);
    if (abs(centerCoc) < 0.35) {
      let probe = vec2<f32>(maxR * 0.45) * u.u_pass.zw;
      let nearProbe = min(
        min(textureSampleLevel(t_src0, s_linear_clamp, clamp(uv + vec2<f32>(probe.x, 0.0), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).a,
            textureSampleLevel(t_src0, s_linear_clamp, clamp(uv - vec2<f32>(probe.x, 0.0), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).a),
        min(textureSampleLevel(t_src0, s_linear_clamp, clamp(uv + vec2<f32>(0.0, probe.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).a,
            textureSampleLevel(t_src0, s_linear_clamp, clamp(uv - vec2<f32>(0.0, probe.y), vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).a),
      );
      if (nearProbe >= -0.5) {
        return vec4<f32>(center.rgb, 0.0);
      }
    }
    for (var i: i32 = 0; i < BOKEH_TAPS; i++) {
      let disc = BOKEH_DISC[i];
      let rPx = disc.z * gatherR;
      let offset = disc.xy * gatherR * u.u_pass.zw;
      let tap = textureSampleLevel(t_src0, s_linear_clamp, clamp(uv + offset, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0);
      let tapCoc = tap.a;

      if (tapCoc > 0.0 && centerCoc > 0.25) {
        let tapR = min(tapCoc, centerCoc) * 0.25;
        let w = smoothstep(rPx - 0.75, rPx + 0.75, tapR);
        farCol += tap.rgb * w;
        farW += w;
      }
      if (tapCoc < -0.5) {
        let tapR = -tapCoc * 0.25;
        let w = smoothstep(rPx - 0.75, rPx + 0.75, tapR);
        nearCol += tap.rgb * w;
        nearW += w;
        nearCov += w;
      }
    }

    let farRgb = select(center.rgb, farCol / farW, farW > 1e-4);
    let nearRgb = select(center.rgb, nearCol / nearW, nearW > 1e-4);
    let nearAlpha = clamp(nearCov / (f32(BOKEH_TAPS) * 0.35), 0.0, 1.0);
    let bokeh = mix(farRgb, nearRgb, nearAlpha);
    return vec4<f32>(bokeh, nearAlpha);
  }

  let sharp = textureSampleLevel(t_src0, s_linear_clamp, uv, 0.0).rgb;
  let bokeh = textureSampleLevel(t_src1, s_linear_clamp, uv, 0.0);
  let coc = signed_coc_px(textureSampleLevel(t_src2, s_nearest_clamp, uv, 0.0).r);
  let farAlpha = smoothstep(0.75, 3.0, abs(coc));
  let blend = clamp(max(farAlpha, bokeh.a), 0.0, 1.0);
  return vec4<f32>(mix(sharp, bokeh.rgb, blend), 1.0);
}
