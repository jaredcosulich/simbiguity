// 3D density volume ray march (WGSL port of volume.frag) with adaptive march
// step count and optional single-scatter self-shadowing from `.b`.
@group(1) @binding(0) var t_volume: texture_3d<f32>;

struct FsIn {
  @location(0) v_world: vec3<f32>,
};

struct FragOut {
  @location(0) o_color: vec4<f32>,
  @location(1) o_emissive: vec4<f32>,
  @location(2) o_surface: vec4<f32>,
  @location(3) o_indirect: vec4<f32>,
};

@fragment
fn fs_main(in: FsIn) -> FragOut {
  let centre = ud.u_model[3].xyz;
  let size = vec3<f32>(ud.u_model[0][0], ud.u_model[1][1], ud.u_model[2][2]);
  let boxMin = centre - 0.5 * size;
  let boxMax = centre + 0.5 * size;

  let eye = u.u_eye.xyz;
  let dir = normalize(in.v_world - eye);
  let safe = select(dir, vec3<f32>(1e-6), abs(dir) < vec3<f32>(1e-6));
  let inv = 1.0 / safe;

  let t0 = (boxMin - eye) * inv;
  let t1 = (boxMax - eye) * inv;
  let tLo = min(t0, t1);
  let tHi = max(t0, t1);
  let tNear = max(max(tLo.x, tLo.y), tLo.z);
  let tFar = min(min(tHi.x, tHi.y), tHi.z);
  let tStart = max(tNear, 0.0);
  if (tFar <= tStart) { discard; }

  let rawSteps = select(64.0, u.u_eye.w, u.u_eye.w >= 2.0);
  let steps = clamp(i32(round(rawSteps)), 64, 320);
  let ds = (tFar - tStart) / f32(steps);
  let scale = u_scale();
  var transmittance = 1.0;
  var accum = vec3<f32>(0.0);
  for (var i: i32 = 0; i < steps; i++) {
    let p = eye + dir * (tStart + (f32(i) + 0.5) * ds);
    let sampleVal = textureSampleLevel(t_volume, s_linear_clamp, (p - boxMin) / size, 0.0);
    let dens = sampleVal.r;
    let lightT = sampleVal.b;
    // CPU r8unorm volumes sample b == 0.0 -> keep today's unshadowed look (1.0).
    // GPU rgba16float volumes write light transmittance in (0, 1] -> ambient floor + direct key light.
    let shade = select(1.0, 0.22 + 0.88 * lightT, lightT > 0.0);
    let sigma = dens * scale;
    let absorbed = 1.0 - exp(-sigma * ds);
    accum += transmittance * absorbed * ud.u_color.rgb * shade;
    transmittance *= 1.0 - absorbed;
  }

  let alpha = 1.0 - transmittance;
  if (alpha < 0.002) { discard; }
  var out: FragOut;
  out.o_color = vec4<f32>(accum / max(alpha, 1e-4), alpha * ud.u_color.a);
  out.o_emissive = vec4<f32>(0.0);
  out.o_surface = vec4<f32>(0.0);
  out.o_indirect = vec4<f32>(0.0);
  return out;
}
