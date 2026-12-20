// wgpu-bindgroups.js — Group 1 bind-group assembly and draw-call encoding
// helpers for `wgpu-dispatch.js` and `WebGPUExecutor`.

import { CommandBufferError, UNIFORMS } from "./command-decode.js";
import {
  PROGRAM_LAYOUT_FAMILY,
  VERTEX_LAYOUT_KIND,
  WGSL_PROGRAMS,
  getOrCreatePipeline,
} from "./wgpu-pipelines.js";
import {
  SLOT_LAYOUT,
  UNIFORM_STRIDE_BYTES,
  UNIFORM_STRIDE_FLOATS,
  stampUniformMeta,
} from "./wgpu-uniforms.js";

const PROBE_ORIGIN_OFF = SLOT_LAYOUT[UNIFORMS.indexOf("u_probeOrigin")].floatOffset;
const PROBE_SPACING_OFF = SLOT_LAYOUT[UNIFORMS.indexOf("u_probeSpacing")].floatOffset;
const PROBE_COUNTS_OFF = SLOT_LAYOUT[UNIFORMS.indexOf("u_probeCounts")].floatOffset;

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

/** Builds the Group 1 texture bind group matching `programId`'s layout family. */
export function buildGroup1BindGroup(exec, programId, passSpec = null) {
  const family = PROGRAM_LAYOUT_FAMILY[programId];
  if (family === "none") return null;
  const s = exec.state;
  const n = exec.neutral;
  const layout = exec.layouts.group1Layouts[family];
  const active = passSpec
    ? new Set([...(passSpec.colorViews ?? []), ...(passSpec.depthView ? [passSpec.depthView] : [])])
    : null;
  const safe = (view, fallback) => (!view || (active && active.has(view)) ? fallback : view);
  const probeView =
    (exec.isRtGiFrameActive?.() && exec.giEngine?.activeProbeEntry?.view) || exec.probes.view;
  let views;
  if (family === "pbr") {
    const heightView = programId === 21 && exec.terrain
      ? exec.terrain.view
      : (programId === 24 && exec.grassBend ? exec.grassBend.view : s.heightView);
    views = [
      safe(s.boundTextures[0], n.neutral[0].view),
      safe(s.boundTextures[1], n.neutral[1].view),
      safe(s.boundTextures[2], n.neutral[2].view),
      safe(s.shadowArrayView, n.shadowArray.view),
      exec.bakedAtlas.view,
      safe(s.shadowCubeViews[0], n.shadowCube.view),
      safe(s.shadowCubeViews[1], n.shadowCube.view),
      safe(s.shadowCubeViews[2], n.shadowCube.view),
      safe(s.shadowCubeViews[3], n.shadowCube.view),
      safe(heightView, n.whiteLin.view),
      safe(s.projView, n.whiteLin.view),
      safe(s.essLutView, n.whiteLin.view),
      safe(s.fresnelLutView, n.whiteLin.view),
      probeView,
      exec.skyIbl ? exec.skyIbl.view : n.zeroFloat2d.view,
      exec.reflProbes ? exec.reflProbes.view : n.zeroFloat2d.view,
    ];
  } else if (family === "pass") {
    views = [
      safe(s.passViews[0], n.zeroFloat2d.view),
      safe(s.passViews[1], n.zeroFloat2d.view),
      safe(s.passViews[2], n.depthOne.view),
      safe(s.passViews[3], n.zeroFloat2d.view),
      safe(s.passViews[4], n.zeroFloat2d.view),
      probeView,
      exec.bakedAtlas.view,
      exec.skyIbl ? exec.skyIbl.view : n.zeroFloat2d.view,
      exec.gradingLut ? exec.gradingLut.view : n.identityLut3d.view,
      exec.reflProbes ? exec.reflProbes.view : n.zeroFloat2d.view,
      safe(exec.giEngine?.denoisedDiffuseView, n.zeroFloat2d.view),
      safe(exec.giEngine?.denoisedSpecView, n.zeroFloat2d.view),
    ];
  } else if (family === "air") {
    views = [
      safe(s.passViews[2], n.depthOne.view),
      safe(s.shadowArrayView, n.shadowArray.view),
      safe(s.shadowCubeViews[0], n.shadowCube.view),
      safe(s.shadowCubeViews[1], n.shadowCube.view),
      safe(s.shadowCubeViews[2], n.shadowCube.view),
      safe(s.shadowCubeViews[3], n.shadowCube.view),
    ];
  } else if (family === "volume_clouds") {
    views = [
      s.volumeEntry.view,
      safe(s.passViews[2], n.depthOne.view),
      safe(s.projView, n.whiteLin.view),
      exec.cloudDetail ? exec.cloudDetail.view : n.neutralCloudDetail3d.view,
      safe(s.passViews[0], n.zeroFloat2d.view),
    ];
  } else if (family === "transmission") {
    views = [
      safe(s.passViews[0], n.zeroFloat2d.view),
      safe(s.passViews[1], n.zeroFloat2d.view),
      safe(s.passViews[2], n.zeroFloat2d.view),
      safe(s.passViews[3], n.zeroFloat2d.view),
      safe(s.passViews[4], n.zeroFloat2d.view),
    ];
  } else if (family === "depth") {
    views = [safe(s.boundTextures[0], n.neutral[0].view)];
  } else {
    views = [
      safe(s.boundTextures[0], n.neutral[0].view),
      exec.grassBend ? exec.grassBend.view : n.whiteLin.view,
    ];
  }
  return exec.device.createBindGroup({
    layout,
    entries: views.map((resource, binding) => ({ binding, resource })),
  });
}

/** Encodes one mesh, instanced, or fullscreen draw call into the active render pass. */
export function recordWgpuDraw(exec, frame, openPassFn, mode, cmd) {
  const s = exec.state;
  if (s.currentId < 0) throw new CommandBufferError("draw issued before any program");
  if (!frame.pass) openPassFn(exec, frame, null);
  const spec = frame.passSpec;
  const pass = frame.pass;
  const pipeline = getOrCreatePipeline(exec, s.currentId, spec, s);

  const vp = computeWgpuViewport(s.viewport, spec.width, spec.height);
  const drawIdx = frame.drawCount++;
  const baseOff = drawIdx * UNIFORM_STRIDE_FLOATS;
  const rtActive = Boolean(exec.isRtGiFrameActive?.());
  stampUniformMeta(
    exec.uniformCpu,
    baseOff,
    exec.uniformBank[s.currentId],
    spec.width,
    spec.height,
    s.viewport,
    rtActive ? 2.0 : 1.0,
  );
  if (rtActive && exec.giEngine?.activeProbeGrid && exec.uniformCpu[baseOff + PROBE_COUNTS_OFF + 3] <= 0.5) {
    const g = exec.giEngine.activeProbeGrid;
    exec.uniformCpu.set(g.origin, baseOff + PROBE_ORIGIN_OFF);
    exec.uniformCpu.set(g.spacing, baseOff + PROBE_SPACING_OFF);
    exec.uniformCpu.set(g.counts, baseOff + PROBE_COUNTS_OFF);
  }

  pass.setPipeline(pipeline);
  pass.setViewport(vp.x, vp.y, vp.width, vp.height, 0, 1);
  pass.setBindGroup(0, exec.group0BindGroup, [drawIdx * UNIFORM_STRIDE_BYTES]);
  const bg1 = buildGroup1BindGroup(exec, s.currentId, spec);
  if (bg1) pass.setBindGroup(1, bg1);

  if (mode === "pass") {
    pass.draw(3, 1, 0, 0);
    frame.hasOps = true;
    return;
  }

  const mesh = s.boundMesh;
  if (!mesh) throw new CommandBufferError("draw issued before any mesh");
  const vsKind = VERTEX_LAYOUT_KIND[WGSL_PROGRAMS[s.currentId][0]];

  pass.setVertexBuffer(0, mesh.vbo);
  if (vsKind === "mesh") {
    pass.setVertexBuffer(1, mesh.sbo);
    pass.setVertexBuffer(2, mesh.lmbo);
  } else if (vsKind === "instanced_xform" || vsKind === "impostor" || vsKind === "instanced_depth") {
    pass.setVertexBuffer(1, mesh.sbo);
  }
  pass.setIndexBuffer(mesh.ibo, "uint32");

  if (mode === "draw") {
    pass.drawIndexed(cmd.count, 1, cmd.first, 0, 0);
  } else if (mode === "instanced") {
    const instCount = Math.floor(cmd.offsets.length / 3);
    if (instCount > 0) {
      const floatOff = frame.instanceFloatCursor;
      exec.instanceCpu.set(cmd.offsets, floatOff);
      frame.instanceFloatCursor += Math.ceil(cmd.offsets.length / 4) * 4;
      pass.setVertexBuffer(1, exec.instanceBuffer, floatOff * 4);
      pass.drawIndexed(cmd.count, instCount, 0, 0, 0);
    }
  } else if (mode === "instancedXform") {
    const instCount = Math.floor(cmd.transforms.length / 12);
    if (instCount > 0) {
      const floatOff = frame.instanceFloatCursor;
      exec.instanceCpu.set(cmd.transforms, floatOff);
      frame.instanceFloatCursor += Math.ceil(cmd.transforms.length / 4) * 4;
      const instSlot = 2;
      pass.setVertexBuffer(instSlot, exec.instanceBuffer, floatOff * 4);
      pass.drawIndexed(cmd.count, instCount, 0, 0, 0);
    }
  }
  frame.hasOps = true;
}
