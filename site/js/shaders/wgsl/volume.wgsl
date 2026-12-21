// 3D density volume ray march (WGSL port of volume.frag).
@group(1) @binding(0) var t_volume: texture_3d<f32>;

const STEPS: i32 = 64;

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

  let ds = (tFar - tStart) / f32(STEPS);
  let scale = u_scale();
  var transmittance = 1.0;
  var accum = vec3<f32>(0.0);
  for (var i: i32 = 0; i < STEPS; i++) {
    let p = eye + dir * (tStart + (f32(i) + 0.5) * ds);
    let dens = textureSampleLevel(t_volume, s_linear_clamp, (p - boxMin) / size, 0.0).r;
    let sigma = dens * scale;
    let absorbed = 1.0 - exp(-sigma * ds);
    accum += transmittance * absorbed * ud.u_color.rgb;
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
