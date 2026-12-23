// wgpu-bindgroups.js — Cached Group 1 bind-group assembly and WebGPU viewport
// coordinate conversion for `wgpu-draw.js` and `WebGPUExecutor`.

import { PROGRAM_LAYOUT_FAMILY } from "./wgpu-pipelines.js";

/** Converts an OpenGL bottom-left viewport rect into a clamped WebGPU top-left viewport. */
export function computeWgpuViewport(vp, targetWidth, targetHeight) {
  const tw = Math.max(1, targetWidth | 0);
  const th = Math.max(1, targetHeight | 0);
  const x = Math.max(0, Math.min(tw - 1, vp.x | 0));
  const w = Math.max(1, Math.min(tw - x, vp.width | 0));
  const h = Math.max(1, Math.min(th, vp.height | 0));
  const y = Math.max(0, Math.min(th - h, th - (vp.y | 0) - h));
  return { x, y, width: w, height: h };
}

/** Clears cached Group 1 bind groups after any texture, volume, atlas, or target recreation. */
export function invalidateGroup1BindGroupCache(exec) {
  if (!exec) return;
  exec.group1Cache?.clear?.();
  exec.group1Generation = (exec.group1Generation ?? 0) + 1;
}

function isActiveAttachment(view, passSpec) {
  if (!passSpec) return false;
  if (passSpec.depthView === view) return true;
  const cv = passSpec.colorViews;
  if (!cv) return false;
  for (let i = 0; i < cv.length; i++) {
    if (cv[i] === view) return true;
  }
  return false;
}

function safeView(view, fallback, passSpec) {
  return !view || isActiveAttachment(view, passSpec) ? fallback : view;
}

/** Fills `out` with the Group 1 texture views for `family` and returns the binding count. */
function collectGroup1Views(exec, programId, family, passSpec, out) {
  const s = exec.state;
  const n = exec.neutral;
  const probeView =
    (exec.isRtGiFrameActive?.() && exec.giEngine?.activeProbeEntry?.view) || exec.probes.view;
  if (family === "pbr") {
    const heightView = programId === 21 && exec.terrain
      ? exec.terrain.view
      : (programId === 24 && exec.grassBend ? exec.grassBend.view : s.heightView);
    out[0] = safeView(s.boundTextures[0], n.neutral[0].view, passSpec);
    out[1] = safeView(s.boundTextures[1], n.neutral[1].view, passSpec);
    out[2] = safeView(s.boundTextures[2], n.neutral[2].view, passSpec);
    out[3] = safeView(s.shadowArrayView, n.shadowArray.view, passSpec);
    out[4] = exec.bakedAtlas.view;
    out[5] = safeView(s.shadowCubeViews[0], n.shadowCube.view, passSpec);
    out[6] = safeView(s.shadowCubeViews[1], n.shadowCube.view, passSpec);
    out[7] = safeView(s.shadowCubeViews[2], n.shadowCube.view, passSpec);
    out[8] = safeView(s.shadowCubeViews[3], n.shadowCube.view, passSpec);
    out[9] = safeView(heightView, n.whiteLin.view, passSpec);
    out[10] = safeView(s.projView, n.whiteLin.view, passSpec);
    out[11] = safeView(s.essLutView, n.whiteLin.view, passSpec);
    out[12] = safeView(s.fresnelLutView, n.whiteLin.view, passSpec);
    out[13] = probeView;
    out[14] = exec.skyIbl ? exec.skyIbl.view : n.zeroFloat2d.view;
    out[15] = s.causticDedicatedView
      ? safeView(s.causticDedicatedView, n.whiteLin.view, passSpec)
      : (exec.reflProbes ? exec.reflProbes.view : n.zeroFloat2d.view);
    return 16;
  }
  if (family === "pass") {
    out[0] = safeView(s.passViews[0], n.zeroFloat2d.view, passSpec);
    out[1] = safeView(s.passViews[1], n.zeroFloat2d.view, passSpec);
    out[2] = safeView(s.passViews[2], n.depthOne.view, passSpec);
    out[3] = safeView(s.passViews[3], n.zeroFloat2d.view, passSpec);
    out[4] = safeView(s.passViews[4], n.zeroFloat2d.view, passSpec);
    out[5] = probeView;
    out[6] = exec.bakedAtlas.view;
    out[7] = exec.skyIbl ? exec.skyIbl.view : n.zeroFloat2d.view;
    out[8] = exec.gradingLut ? exec.gradingLut.view : n.identityLut3d.view;
    out[9] = exec.reflProbes ? exec.reflProbes.view : n.zeroFloat2d.view;
    out[10] = safeView(exec.giEngine?.denoisedDiffuseView, n.zeroFloat2d.view, passSpec);
    out[11] = safeView(exec.giEngine?.denoisedSpecView, n.zeroFloat2d.view, passSpec);
    return 12;
  }
  if (family === "air") {
    out[0] = safeView(s.passViews[2], n.depthOne.view, passSpec);
    out[1] = safeView(s.shadowArrayView, n.shadowArray.view, passSpec);
    out[2] = safeView(s.shadowCubeViews[0], n.shadowCube.view, passSpec);
    out[3] = safeView(s.shadowCubeViews[1], n.shadowCube.view, passSpec);
    out[4] = safeView(s.shadowCubeViews[2], n.shadowCube.view, passSpec);
    out[5] = safeView(s.shadowCubeViews[3], n.shadowCube.view, passSpec);
    out[6] = safeView(s.passViews[0], n.zeroFloat2d.view, passSpec);
    return 7;
  }
  if (family === "volume_clouds") {
    out[0] = s.volumeEntry.view;
    out[1] = safeView(s.passViews[2], n.depthOne.view, passSpec);
    out[2] = safeView(s.projView, n.whiteLin.view, passSpec);
    out[3] = exec.cloudDetail ? exec.cloudDetail.view : n.neutralCloudDetail3d.view;
    out[4] = safeView(s.passViews[0], n.zeroFloat2d.view, passSpec);
    return 5;
  }
  if (family === "transmission") {
    out[0] = safeView(s.passViews[0], n.zeroFloat2d.view, passSpec);
    out[1] = safeView(s.passViews[1], n.zeroFloat2d.view, passSpec);
    out[2] = safeView(s.passViews[2], n.zeroFloat2d.view, passSpec);
    out[3] = safeView(s.passViews[3], n.zeroFloat2d.view, passSpec);
    out[4] = safeView(s.passViews[4], n.zeroFloat2d.view, passSpec);
    return 5;
  }
  if (family === "depth") {
    out[0] = safeView(s.boundTextures[0], n.neutral[0].view, passSpec);
    return 1;
  }
  out[0] = safeView(s.boundTextures[0], n.neutral[0].view, passSpec);
  out[1] = exec.grassBend ? exec.grassBend.view : n.whiteLin.view;
  return 2;
}

/** Looks up or builds the cached Group 1 texture bind group for `(family, views...)`. */
export function buildGroup1BindGroup(exec, programId, passSpec = null) {
  const family = PROGRAM_LAYOUT_FAMILY[programId];
  if (family === "none") return null;
  const views = exec._group1Views || (exec._group1Views = new Array(16));
  const count = collectGroup1Views(exec, programId, family, passSpec, views);

  let cache = exec.group1Cache;
  if (!cache) cache = exec.group1Cache = new Map();
  let node = cache.get(family);
  if (!node) {
    node = new Map();
    cache.set(family, node);
  }
  for (let i = 0; i < count - 1; i++) {
    const v = views[i];
    let next = node.get(v);
    if (!next) {
      next = new Map();
      node.set(v, next);
    }
    node = next;
  }
  const lastView = views[count - 1];
  let bg = node.get(lastView);
  if (bg) return bg;

  const entries = new Array(count);
  for (let i = 0; i < count; i++) {
    entries[i] = { binding: i, resource: views[i] };
  }
  bg = exec.device.createBindGroup({
    layout: exec.layouts.group1Layouts[family],
    entries,
  });
  node.set(lastView, bg);
  return bg;
}
