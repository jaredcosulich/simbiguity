import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  NATIVE_SCALE,
  UPSCALER_BALANCED_SCALE,
  UPSCALER_MIN_SCALE,
  UPSCALER_QUALITY_SCALE,
  UPSCALER_ULTRA_QUALITY_SCALE,
  normalizeScaleLock,
  resolveViewportDimensions,
  stepRenderScale,
} from "./render-scale.js";

describe("resolveViewportDimensions", () => {
  // Keeps native display output unchanged while scaling internal shading at FSR 2 Quality 67 percent.
  it("keeps native display output and scales internal shading at 67 percent", () => {
    const vp = resolveViewportDimensions(1280, 720, 1, UPSCALER_QUALITY_SCALE);
    assert.equal(vp.displayWidth, 1280);
    assert.equal(vp.displayHeight, 720);
    assert.equal(vp.renderWidth, Math.round(1280 * 0.67));
    assert.equal(vp.renderHeight, Math.round(720 * 0.67));
    assert.equal(vp.scale, UPSCALER_QUALITY_SCALE);
    assert.equal(vp.upscaling, true);
  });

  // Applies DPR to native output and marks upscaling false at full native scale.
  it("applies device pixel ratio to display size at native scale", () => {
    const vp = resolveViewportDimensions(800, 500, 2, NATIVE_SCALE);
    assert.deepEqual(vp, {
      displayWidth: 1600,
      displayHeight: 1000,
      renderWidth: 1600,
      renderHeight: 1000,
      scale: 1,
      upscaling: false,
    });
    assert.equal(UPSCALER_MIN_SCALE, 0.5);
    assert.equal(UPSCALER_BALANCED_SCALE, 0.59);
    assert.equal(UPSCALER_ULTRA_QUALITY_SCALE, 0.77);
  });

  // Clamps out-of-range scales and sanitizes non-finite or zero viewport inputs to valid pixels.
  it("clamps invalid inputs and out-of-bounds scales safely", () => {
    const clamped = resolveViewportDimensions(1000, 600, 1, 0.1, 0.5);
    assert.equal(clamped.scale, 0.5);
    assert.equal(clamped.renderWidth, 500);
    assert.equal(clamped.renderHeight, 300);

    const sanitized = resolveViewportDimensions(0, -10, Number.NaN, Number.NaN, Number.NaN);
    assert.deepEqual(sanitized, {
      displayWidth: 1,
      displayHeight: 1,
      renderWidth: 1,
      renderHeight: 1,
      scale: 1,
      upscaling: false,
    });
  });
});

describe("normalizeScaleLock", () => {
  // Treats null, undefined, auto, and non-numeric inputs as unlocked dynamic resolution.
  it("returns null for auto or non-numeric lock inputs", () => {
    assert.equal(normalizeScaleLock(null), null);
    assert.equal(normalizeScaleLock(undefined), null);
    assert.equal(normalizeScaleLock("auto"), null);
    assert.equal(normalizeScaleLock("not-a-number"), null);
    assert.equal(normalizeScaleLock(Number.POSITIVE_INFINITY), null);
  });

  // Clamps finite numeric lock requests into the allowed minScale..1 range.
  it("clamps numeric lock values between minScale and native", () => {
    assert.equal(normalizeScaleLock(0.67, 0.5), 0.67);
    assert.equal(normalizeScaleLock("0.77", 0.5), 0.77);
    assert.equal(normalizeScaleLock(0.1, 0.5), 0.5);
    assert.equal(normalizeScaleLock(2.0, 0.5), 1);
  });
});

describe("stepRenderScale", () => {
  // Returns the locked scale unchanged with zero calm streak whenever scaleLock is active.
  it("holds locked scale regardless of frame load", () => {
    const next = stepRenderScale({
      scale: 1,
      scaleLock: 0.67,
      calm: 10,
      minScale: 0.5,
      budgetMs: 16,
      calmFrames: 3,
      recover: 0.05,
      load: 40,
    });
    assert.deepEqual(next, { scale: 0.67, calm: 0 });
  });

  // Shrinks scale when load exceeds 85 percent of budget and recovers after calmFrames calm frames.
  it("shrinks on overload and recovers after calm streak", () => {
    const shrunk = stepRenderScale({
      scale: 1,
      scaleLock: null,
      calm: 5,
      minScale: 0.5,
      budgetMs: 16,
      calmFrames: 2,
      recover: 0.1,
      load: 32,
    });
    assert.ok(shrunk.scale < 1 && shrunk.scale >= 0.5);
    assert.equal(shrunk.calm, 0);

    const calm1 = stepRenderScale({
      scale: 0.7,
      scaleLock: null,
      calm: 0,
      minScale: 0.5,
      budgetMs: 16,
      calmFrames: 2,
      recover: 0.1,
      load: 4,
    });
    assert.deepEqual(calm1, { scale: 0.7, calm: 1 });

    const calm2 = stepRenderScale({
      scale: 0.7,
      scaleLock: null,
      calm: 1,
      minScale: 0.5,
      budgetMs: 16,
      calmFrames: 2,
      recover: 0.1,
      load: 4,
    });
    assert.ok(Math.abs(calm2.scale - 0.8) < 1e-12);
    assert.equal(calm2.calm, 2);

    const steady = stepRenderScale({
      scale: 0.8,
      scaleLock: null,
      calm: 4,
      minScale: 0.5,
      budgetMs: 16,
      calmFrames: 2,
      recover: 0.1,
      load: 10,
    });
    assert.deepEqual(steady, { scale: 0.8, calm: 0 });

    const capped = stepRenderScale({
      scale: 0.72,
      scaleLock: null,
      calm: 5,
      minScale: 0.5,
      maxScale: 0.75,
      budgetMs: 16,
      calmFrames: 2,
      recover: 0.1,
      load: 4,
    });
    assert.equal(capped.scale, 0.75);
  });
});
