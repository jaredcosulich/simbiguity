// texture-residency-upload.js — Pure tier math, GPU storage allocation/shrink,
// and per-frame byte-paced level upload scheduling for `texture-residency.js`.

import { decodeBc3ToRgba } from "./sbtex-decode.js";

/** Default detail map resolution (256x256 mip chain down to 4x4). */
export const DETAIL_MAP_SIZE = 256;

export function mipLevelsForTopDim(topDim) {
  const dim = Math.max(4, topDim | 0);
  return Math.max(1, Math.round(Math.log2(dim / 4)) + 1);
}

export function mipChainTexelsJs(topDim) {
  if (!topDim || topDim <= 0) return 0;
  let sum = 0;
  let s = topDim | 0;
  while (s >= 4) {
    sum += s * s;
    s >>= 1;
  }
  return sum;
}

export function residencyTierBytes(tier, bytesPerTexelX4) {
  if (!tier || tier <= 0) return 0;
  const texels = 2 * mipChainTexelsJs(tier) + mipChainTexelsJs(DETAIL_MAP_SIZE);
  return Math.ceil((texels * bytesPerTexelX4) / 4);
}

export function clampPow2TierJs(val, maxTier) {
  const top = Math.max(64, Math.min(2048, maxTier | 0));
  let t = 64;
  const v = Math.max(64, Math.min(top, val | 0));
  while (t * 2 <= v) t *= 2;
  return t;
}

export function formatMaxTierForAsset(fileFormat, bindingMaxTier, globalMaxMip) {
  const bMax = bindingMaxTier && bindingMaxTier >= 64 ? bindingMaxTier : 512;
  let fmtCap = bMax;
  if (fileFormat === "astc") fmtCap = Math.min(bMax, 1024);
  else if (fileFormat === "etc2") fmtCap = Math.min(bMax, 512);
  return clampPow2TierJs(Math.min(fmtCap, globalMaxMip), 2048);
}

export function levelIndexForDim(topDim, dim) {
  return Math.max(0, Math.round(Math.log2(topDim / Math.max(4, dim))));
}

export function computeCompleteTier(writtenSet, topDim) {
  if (!topDim || topDim < 4) return 0;
  let highest = 0;
  for (let d = 4; d <= topDim; d *= 2) {
    if (writtenSet.has(`0:${d}`) && writtenSet.has(`1:${d}`)) {
      highest = d;
    } else {
      break;
    }
  }
  return highest;
}

export function isDetailComplete(writtenSet) {
  for (let d = 4; d <= DETAIL_MAP_SIZE; d *= 2) {
    if (!writtenSet.has(`2:${d}`)) return false;
  }
  return true;
}

function decodeMipIfNeeded(formatInfo, mip) {
  if (formatInfo.uploadMode === "compressed") return mip;
  return {
    width: mip.width,
    height: mip.height,
    data: decodeBc3ToRgba(mip.data, mip.width, mip.height),
  };
}

function clearColorWrittenKeys(entry) {
  for (const k of [...entry.written]) {
    if (k.startsWith("0:") || k.startsWith("1:")) entry.written.delete(k);
  }
}

export function ensureEntryGpuStorage(state, e) {
  if (!state.useStreamedApi) return;
  const target = e.hiFailed ? Math.min(512, e.requestedTier) : e.requestedTier;
  if (target < 64) return;
  const { exec, gpuFormatTag } = state;

  if (e.allocatedTopDim === 0) {
    // Wait until at least the 64px coarse tier has arrived before allocating
    // so the procedural startup fallback stays visible until real scan data exists.
    if (!e.baseCache[0].has(64) || !e.baseCache[1].has(64)) return;
    const levels = mipLevelsForTopDim(target);
    exec.allocateStreamedTexture(e.binding.albedo, gpuFormatTag, e.albedoSrgb, target, levels);
    exec.allocateStreamedTexture(e.binding.surface, gpuFormatTag, false, target, levels);
    e.allocatedTopDim = target;
    if (!e.detailAllocated) {
      exec.allocateStreamedTexture(
        e.binding.detail,
        gpuFormatTag,
        false,
        DETAIL_MAP_SIZE,
        mipLevelsForTopDim(DETAIL_MAP_SIZE),
      );
      e.detailAllocated = true;
    }
    return;
  }

  if (e.allocatedTopDim < target) {
    const levels = mipLevelsForTopDim(target);
    exec.allocateStreamedTexture(e.binding.albedo, gpuFormatTag, e.albedoSrgb, target, levels);
    exec.allocateStreamedTexture(e.binding.surface, gpuFormatTag, false, target, levels);
    e.allocatedTopDim = target;
    e.residentTier = 0;
    clearColorWrittenKeys(e);
  } else if (e.allocatedTopDim > target) {
    exec.releaseStreamedTexture(e.binding.albedo, target);
    exec.releaseStreamedTexture(e.binding.surface, target);
    e.allocatedTopDim = target;
    e.residentTier = 0;
    clearColorWrittenKeys(e);
    for (let c = 0; c < 2; c++) {
      for (const dim of [...e.hiCache[c].keys()]) {
        if (dim > target) e.hiCache[c].delete(dim);
      }
    }
  }
}

export function collectPendingResidencyUploads(state) {
  const queue = [];
  for (const e of state.scannedEntries) {
    ensureEntryGpuStorage(state, e);
    if (e.allocatedTopDim === 0) continue;
    const top = e.allocatedTopDim;
    for (let ch = 0; ch < 2; ch++) {
      for (const cache of [e.baseCache[ch], e.hiCache[ch]]) {
        for (const [dim, mip] of cache) {
          if (dim <= top && !e.written.has(`${ch}:${dim}`)) {
            queue.push({ entry: e, channel: ch, dim, mip, topDim: top });
          }
        }
      }
    }
    if (e.detailAllocated) {
      for (const [dim, mip] of e.baseCache[2]) {
        if (dim <= DETAIL_MAP_SIZE && !e.written.has(`2:${dim}`)) {
          queue.push({ entry: e, channel: 2, dim, mip, topDim: DETAIL_MAP_SIZE });
        }
      }
    }
  }
  queue.sort((a, b) => a.dim - b.dim || a.entry.index - b.entry.index || a.channel - b.channel);
  return queue;
}

export function scheduleResidencyFlush(state, onFlush) {
  if (state.flushScheduled || state.ac.signal.aborted) return;
  state.flushScheduled = true;
  const run = () => {
    state.flushScheduled = false;
    if (!state.ac.signal.aborted) onFlush();
  };
  if (typeof state.scheduleNextFlush === "function") {
    state.scheduleNextFlush(run);
  } else if (typeof globalThis.requestAnimationFrame === "function") {
    globalThis.requestAnimationFrame(run);
  } else {
    setTimeout(run, 0);
  }
}

export function flushResidencyUploads(state, emitStatus, frameBudget = state.maxUploadBytesPerFrame) {
  if (state.ac.signal.aborted || !state.useStreamedApi) {
    return { uploadedBytes: 0, remaining: 0 };
  }
  const queue = collectPendingResidencyUploads(state);
  let uploadedBytes = 0;
  let count = 0;
  const touched = new Set();

  for (const item of queue) {
    const prepared = decodeMipIfNeeded(state.formatInfo, item.mip);
    const byteCost = prepared.data.byteLength;
    if (count > 0 && uploadedBytes + byteCost > frameBudget) break;
    const slotId =
      item.channel === 0
        ? item.entry.binding.albedo
        : item.channel === 1
          ? item.entry.binding.surface
          : item.entry.binding.detail;
    state.exec.writeStreamedLevel(slotId, levelIndexForDim(item.topDim, item.dim), prepared);
    item.entry.written.add(`${item.channel}:${item.dim}`);
    uploadedBytes += byteCost;
    count += 1;
    touched.add(item.entry);
  }

  const remaining = queue.length - count;
  if (touched.size > 0) {
    for (const e of touched) {
      e.residentTier = computeCompleteTier(e.written, e.allocatedTopDim);
      e.detailResident = isDetailComplete(e.written);
    }
    emitStatus(state);
  }
  if (remaining > 0) {
    scheduleResidencyFlush(state, () => flushResidencyUploads(state, emitStatus, state.maxUploadBytesPerFrame));
  }
  return { uploadedBytes, remaining };
}
