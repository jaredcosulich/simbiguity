import test from "node:test";
import assert from "node:assert";
import { buildTorches, updateTorches, showPresetReadouts } from "./torch-preset.js";

// The RC, torch, and recharge readout blocks are mutually exclusive:
// exactly one is visible for each preset.
test("showPresetReadouts shows only the active preset readout block", () => {
    const doc = fakeDoc();
    showPresetReadouts(doc, "torch");
    assert.strictEqual(doc.els["rc-readouts"].hidden, true);
    assert.strictEqual(doc.els["torch-readouts"].hidden, false);
    assert.strictEqual(doc.els["recharge-readouts"].hidden, true);
    showPresetReadouts(doc, "recharge");
    assert.strictEqual(doc.els["rc-readouts"].hidden, true);
    assert.strictEqual(doc.els["torch-readouts"].hidden, true);
    assert.strictEqual(doc.els["recharge-readouts"].hidden, false);
    showPresetReadouts(doc, "lc");
    assert.strictEqual(doc.els["rc-readouts"].hidden, false);
    assert.strictEqual(doc.els["torch-readouts"].hidden, true);
    assert.strictEqual(doc.els["recharge-readouts"].hidden, true);
});

/** A stand-in page: getElementById hands back one plain object per id. */
function fakeDoc() {
    const els = {};
    return { els, getElementById: (id) => (els[id] ??= { textContent: "" }) };
}

/** A stand-in circuit that records what the preset asks of it. */
function fakeCircuit() {
    let next = 0;
    const calls = { cells: [], bulbs: [], plot1: [], plot2: [] };
    return {
        calls,
        node: () => next++,
        cell: (plus, minus, chemistry, capacityAh) => {
            calls.cells.push({ plus, minus, chemistry, capacityAh });
            return calls.cells.length * 2 - 2;
        },
        bulb: (plus, minus, volts, watts) => {
            calls.bulbs.push({ plus, minus, volts, watts });
            return calls.bulbs.length * 2 - 1;
        },
        plotPush: (v) => calls.plot1.push(v),
        plotPush2: (v) => calls.plot2.push(v),
        stateOfCharge: (id) => (id === 0 ? 0.5 : 1),
        time: () => 3600,
    };
}

// Each torch is a cell and a 1.5 V, 0.75 W bulb across the same two nodes,
// one torch per chemistry, and the table rows get the cells' names.
test("buildTorches wires one cell and bulb per torch and labels the rows", () => {
    const c = fakeCircuit();
    const doc = fakeDoc();
    const torches = buildTorches(c, doc);
    assert.deepStrictEqual(torches, [{ cell: 0, bulb: 1 }, { cell: 2, bulb: 3 }]);
    assert.deepStrictEqual(c.calls.cells.map((x) => x.chemistry), [0, 1]);
    c.calls.bulbs.forEach((b, i) => {
        assert.strictEqual(b.volts, 1.5);
        assert.strictEqual(b.watts, 0.75);
        assert.strictEqual(b.plus, c.calls.cells[i].plus);
        assert.strictEqual(b.minus, c.calls.cells[i].minus);
    });
    assert.strictEqual(doc.els["torch-label-0"].textContent, "Alkaline AA");
    assert.strictEqual(doc.els["torch-label-1"].textContent, "NiMH AA");
});

// Readouts: charge from the bridge, terminal voltage from the results
// (slot 0 of the cell's 4), brightness from slot 3 of the bulb's, the
// first torch on plot line 1 and the second on line 2, and the clock.
test("updateTorches fills each row, plots both voltages and shows the clock", () => {
    const c = fakeCircuit();
    const doc = fakeDoc();
    const torches = [{ cell: 0, bulb: 1 }, { cell: 2, bulb: 3 }];
    const parts = new Array(16).fill(0);
    parts[0] = 1.25; parts[1 * 4 + 3] = 0.4;
    parts[2 * 4] = 1.3; parts[3 * 4 + 3] = 0.9;
    updateTorches(c, torches, parts, [], doc);
    assert.deepStrictEqual(c.calls.plot1, [1.25]);
    assert.deepStrictEqual(c.calls.plot2, [1.3]);
    assert.strictEqual(doc.els["torch-soc-0"].textContent, "50%");
    assert.strictEqual(doc.els["torch-v-0"].textContent, "1.250 V");
    assert.strictEqual(doc.els["torch-glow-1"].textContent, "90%");
    assert.match(doc.els["torch-status-0"].textContent, /^dimming/);
    assert.strictEqual(doc.els["torch-status-1"].textContent, "");
    assert.strictEqual(doc.els["torch-clock"].textContent, "1:00");
});
