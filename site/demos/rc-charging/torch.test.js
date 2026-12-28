import test from "node:test";
import assert from "node:assert";
import {
    TORCH_CELLS, torchStepSeconds, presetStepSeconds, presetPlotRange,
    formatClock, formatPercent, torchStatus,
} from "./torch.js";

// Only the cell presets (torch and recharge) run sped up; RC and LC advance in
// real time, one tick per tick.
test("presetStepSeconds speeds up torch and recharge only", () => {
    assert.ok(Math.abs(presetStepSeconds("torch", 30, 0.016) - 28.8) < 1e-12);
    assert.ok(Math.abs(presetStepSeconds("recharge", 30, 0.016) - 28.8) < 1e-12);
    assert.strictEqual(presetStepSeconds("rc", 30, 0.016), 0.016);
    assert.strictEqual(presetStepSeconds("lc", 120, 0.016), 0.016);
});

// Recharge zooms onto 0.9-1.5 V, torch plots 0-2 V, and RC/LC keep 0-12 V.
test("presetPlotRange fits each preset's voltages", () => {
    assert.deepStrictEqual(presetPlotRange("recharge"), [0.9, 1.5]);
    assert.deepStrictEqual(presetPlotRange("torch"), [0, 2]);
    assert.deepStrictEqual(presetPlotRange("rc"), [0, 12]);
    assert.deepStrictEqual(presetPlotRange("lc"), [0, 12]);
});

// The demo compares an alkaline AA (chemistry 0) with a NiMH AA (chemistry
// 1) at their typical capacities, matching the Rust Chemistry::ALL order.
test("TORCH_CELLS compares alkaline and NiMH AA cells", () => {
    assert.deepStrictEqual(
        TORCH_CELLS.map(({ chemistry, capacityAh }) => [chemistry, capacityAh]),
        [[0, 2.5], [1, 2.0]],
    );
    assert.ok(Object.isFrozen(TORCH_CELLS));
});

// At 30 simulated minutes per real second, one 16 ms tick advances
// 30 × 60 × 0.016 = 28.8 simulated seconds.
test("torchStepSeconds scales real ticks to simulated seconds", () => {
    assert.ok(Math.abs(torchStepSeconds(30, 0.016) - 28.8) < 1e-12);
    assert.strictEqual(torchStepSeconds(1, 1), 60);
    assert.strictEqual(torchStepSeconds(0, 0.016), 0);
});

// Simulated time reads as hours:minutes, minutes zero-padded, hours free to
// pass 24, and negative time shown as 0:00.
test("formatClock shows hours and padded minutes", () => {
    assert.strictEqual(formatClock(0), "0:00");
    assert.strictEqual(formatClock(59), "0:00");
    assert.strictEqual(formatClock(65 * 60), "1:05");
    assert.strictEqual(formatClock(4 * 3600), "4:00");
    assert.strictEqual(formatClock(25 * 3600 + 30 * 60), "25:30");
    assert.strictEqual(formatClock(-10), "0:00");
});

// A fraction becomes a whole percentage; a missing value (NaN from the
// bridge, null, undefined) becomes a dash rather than "NaN%".
test("formatPercent rounds to whole percent and dashes missing values", () => {
    assert.strictEqual(formatPercent(1), "100%");
    assert.strictEqual(formatPercent(0.734), "73%");
    assert.strictEqual(formatPercent(0), "0%");
    assert.strictEqual(formatPercent(NaN), "–");
    assert.strictEqual(formatPercent(null), "–");
    assert.strictEqual(formatPercent(undefined), "–");
});

// A flat cell shows the engine's own explanation; a dim bulb gets a hint;
// a bright one says nothing. Another part's flat-battery issue is ignored.
test("torchStatus explains a flat cell, hints at dimming, else stays quiet", () => {
    const issues = [{ kind: "battery-drained", part: 2, message: "battery 2 is flat" }];
    assert.strictEqual(torchStatus(issues, 2, 0), "battery 2 is flat");
    assert.match(torchStatus(issues, 0, 0.3), /^dimming/);
    assert.strictEqual(torchStatus([], 0, 0.9), "");
    assert.strictEqual(torchStatus([], 0, null), "");
});
