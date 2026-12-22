// cull.wgsl — GPU frustum culling compute shader for static geometry segments.
// Tests each draw's world-space AABB against 6 inward-facing frustum planes
// using the conservative positive-vertex rule matching Rust `Plane::keeps_aabb`
// and `planes_intersect_aabb`, writing `DrawIndexedIndirectArgs` (`instanceCount`
// 1 if visible, 0 if culled).

struct CullParams {
  planes: array<vec4<f32>, 6>,
  drawCount: u32,
  _pad0: u32,
  _pad1: u32,
  _pad2: u32,
};

struct DrawBoundsEntry {
  minAndCount: vec4<f32>, // xyz = aabb min, w = bitcast<f32>(indexCount)
  maxAndFirst: vec4<f32>, // xyz = aabb max, w = bitcast<f32>(firstIndex)
};

struct DrawIndexedIndirectArgs {
  indexCount: u32,
  instanceCount: u32,
  firstIndex: u32,
  baseVertex: i32,
  firstInstance: u32,
};

@group(0) @binding(0) var<uniform> params: CullParams;
@group(0) @binding(1) var<storage, read> bounds: array<DrawBoundsEntry>;
@group(0) @binding(2) var<storage, read_write> indirectArgs: array<DrawIndexedIndirectArgs>;

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
  let idx = gid.x;
  if (idx >= params.drawCount) {
    return;
  }
  let entry = bounds[idx];
  let bmin = entry.minAndCount.xyz;
  let bmax = entry.maxAndFirst.xyz;
  let indexCount = bitcast<u32>(entry.minAndCount.w);
  let firstIndex = bitcast<u32>(entry.maxAndFirst.w);

  var visible = bmin.x <= bmax.x && bmin.y <= bmax.y && bmin.z <= bmax.z;
  if (visible) {
    let absMax = max(abs(bmin), abs(bmax));
    for (var i = 0u; i < 6u; i = i + 1u) {
      let p = params.planes[i];
      let px = select(bmin.x, bmax.x, p.x >= 0.0);
      let py = select(bmin.y, bmax.y, p.y >= 0.0);
      let pz = select(bmin.z, bmax.z, p.z >= 0.0);
      let l1 = abs(p.x) + abs(p.y) + abs(p.z);
      // Conservative margin matching SHADOW_CULL_EPSILON (1e-4) plus f32 rounding
      // headroom so GPU culling never drops a draw kept by CPU `planes_intersect_aabb`.
      let eps = 2e-4 * l1 + 1e-5 * (abs(p.w) + dot(abs(p.xyz), absMax));
      if (p.x * px + p.y * py + p.z * pz + p.w < -eps) {
        visible = false;
        break;
      }
    }
  }

  indirectArgs[idx].indexCount = indexCount;
  indirectArgs[idx].instanceCount = select(0u, 1u, visible);
  indirectArgs[idx].firstIndex = firstIndex;
  indirectArgs[idx].baseVertex = 0;
  indirectArgs[idx].firstInstance = 0u;
}
