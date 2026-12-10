import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  aliasBannerInfo,
  epochsInsightText,
  filterInsightText,
  formatAliasStats,
  formatEpochsStats,
  formatFilterStats,
  formatSyncStats,
  syncInsightText,
} from "./readouts.js";

describe("formatFilterStats", () => {
  // Formats peak frequency, correlation, hum power, and alpha power readouts.
  it("formats filter view summary metrics with expected precision", () => {
    const stats = formatFilterStats({
      filteredPeakHz: 10.16,
      corrRaw: 0.341,
      corrFiltered: 0.972,
      rawHumPower: 1.62,
      filteredHumPower: 0.0014,
      rawAlphaPower: 0.51,
      filteredAlphaPower: 0.49,
    });
    assert.equal(stats.peak, "10.2 Hz");
    assert.equal(stats.corr, "0.34 → 0.97");
    assert.equal(stats.humPower, "1.62 → 0.001");
    assert.equal(stats.alphaPower, "0.51 → 0.49");
  });
});

describe("filterInsightText", () => {
  // Describes active pipeline stages and falls back cleanly when all filters are off.
  it("describes active stages and raw fallback cleanly", () => {
    const summary = { corrRaw: 0.3, corrFiltered: 0.95, rawHumPower: 1.6, filteredHumPower: 0.002 };
    const active = filterInsightText(summary, {
      notchOn: true,
      notchQ: 30,
      bandpassOn: true,
      bpLowHz: 6,
      bpHighHz: 18,
      zeroPhase: true,
      robustScaleOn: true,
    });
    assert.match(active, /50 Hz notch/);
    assert.match(active, /6–18 Hz Butterworth band-pass/);
    assert.match(active, /zero-phase filtfilt/);
    assert.match(active, /UBM robust/);

    const raw = filterInsightText(summary, {
      notchOn: false,
      bandpassOn: false,
      zeroPhase: true,
      robustScaleOn: false,
    });
    assert.match(raw, /No filtering active/);
  });
});

describe("aliasBannerInfo", () => {
  // Emits a warning banner when tone exceeds Nyquist and an ok banner when resolved.
  it("distinguishes aliased ghost tones from cleanly resolved tones", () => {
    const aliased = aliasBannerInfo({ toneHz: 130, nyquistHz: 100, rateHz: 200, aliasHz: 70 });
    assert.equal(aliased.isAliased, true);
    assert.equal(aliased.className, "banner banner-warn");
    assert.match(aliased.text, /70 Hz ghost tone/);

    const ok = aliasBannerInfo({ toneHz: 130, nyquistHz: 160, rateHz: 320, aliasHz: 130 });
    assert.equal(ok.isAliased, false);
    assert.equal(ok.className, "banner banner-ok");
    assert.match(ok.text, /Resolved cleanly/);
  });
});

describe("formatAliasStats", () => {
  // Formats tone, Nyquist, apparent alias, and PSD peak frequencies in Hz.
  it("formats aliasing frequencies with Hz units", () => {
    const s = formatAliasStats({ toneHz: 130, nyquistHz: 100, aliasHz: 70, psdPeakHz: 70.3 });
    assert.deepEqual(s, { tone: "130 Hz", nyquist: "100 Hz", alias: "70.0 Hz", peak: "70.3 Hz" });
  });
});

describe("formatEpochsStats", () => {
  // Formats single-trial RMS, averaged RMS, theoretical RMS, and SNR progression.
  it("formats trial averaging stats and insight text", () => {
    const summary = {
      numTrials: 100,
      singleRms: 2.012,
      avgRms: 0.198,
      theoreticalRms: 0.200,
      singleSnr: 0.50,
      avgSnr: 5.05,
    };
    assert.deepEqual(formatEpochsStats(summary), {
      rms1: "2.012",
      rmsN: "0.198",
      theory: "0.200",
      snr: "0.50 → 5.05",
    });
    const text = epochsInsightText(summary);
    assert.match(text, /N = 100/);
    assert.match(text, /0\.198/);
  });
});

describe("formatSyncStats", () => {
  // Formats PLV, coherence, peak cross-correlation, mean phase difference, and insight branches.
  it("formats synchrony stats and switches insight copy at high vs low PLV", () => {
    const locked = {
      plv: 0.998,
      coherenceAt10Hz: 0.999,
      maxXcorr: 0.97,
      maxXcorrLagMs: 12.5,
      meanDphiDeg: 45.0,
    };
    assert.deepEqual(formatSyncStats(locked), {
      plv: "0.998",
      coherence: "0.999",
      xcorr: "0.97 @ 13 ms",
      meanDphi: "45.0°",
    });
    assert.match(syncInsightText(locked), /clusters tightly/);
    assert.match(syncInsightText({ ...locked, plv: 0.25 }), /cancelling the resultant vector/);
  });
});
