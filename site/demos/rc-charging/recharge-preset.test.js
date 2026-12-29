import test from "node:test";
import assert from "node:assert";
import {
    RECHARGE_CELLS, RECHARGE_INITIAL_SOC, RECHARGE_SUPPLY_VOLTS, RECHARGE_RESISTOR_OHMS,
    formatChargingMilliamps, rechargeStatus, buildRecharge, updateRecharge,
} from "./recharge-preset.js";
import { circuitClass, SimbiguityError } from "../../js/simbiguity.js";

/** A stand-in page: getElementById hands back one plain object per id. */
function fakeDoc() {
    const els = {};
    return { els, getElementById: (id) => (els[id] ??= { textContent: "" }) };
}

/** A stand-in circuit that records what the recharge preset asks of it. */
function fakeCircuit() {
    let nextNode = 0;
    let nextPart = 0;
    const calls = { batteries: [], resistors: [], cellsAt: [], plot1: [], plot2: [] };
    return {
        calls,
        node: () => nextNode++,
        battery: (plus, minus, volts) => {
            const id = nextPart++;
            calls.batteries.push({ id, plus, minus, volts });
            return id;
        },
        resistor: (a, b, ohms) => {
            const id = nextPart++;
            calls.resistors.push({ id, a, b, ohms });
            return id;
        },
        cellAt: (plus, minus, chemistry, capacityAh, soc) => {
            const id = nextPart++;
            calls.cellsAt.push({ id, plus, minus, chemistry, capacityAh, soc });
            return id;
        },
        plotPush: (v) => calls.plot1.push(v),
        plotPush2: (v) => calls.plot2.push(v),
        stateOfCharge: (id) => (id === 2 ? 0.29 : 0.1),
        time: () => 3600,
    };
}

// The bench charger puts NiMH first (plot line 1) and alkaline second (line 2),
// starting both at 10% across a 1.6 V supply through a 1 ohm charging resistor.
test("RECHARGE_CELLS defines NiMH first and alkaline second with frozen constants", () => {
    assert.deepStrictEqual(
        RECHARGE_CELLS.map(({ chemistry, capacityAh, label }) => [chemistry, capacityAh, label]),
        [[1, 2.0, "NiMH AA"], [0, 2.5, "Alkaline AA"]],
    );
    assert.ok(Object.isFrozen(RECHARGE_CELLS));
    assert.strictEqual(RECHARGE_INITIAL_SOC, 0.1);
    assert.strictEqual(RECHARGE_SUPPLY_VOLTS, 1.6);
    assert.strictEqual(RECHARGE_RESISTOR_OHMS, 1.0);
});

// Negative solver current into a cell is formatted as positive charging milliamps,
// zero or discharging current clamps to 0 mA, and missing values show a dash.
test("formatChargingMilliamps formats charging current in mA and dashes missing values", () => {
    assert.strictEqual(formatChargingMilliamps(-0.404), "404 mA");
    assert.strictEqual(formatChargingMilliamps(-0.3524), "352 mA");
    assert.strictEqual(formatChargingMilliamps(0), "0 mA");
    assert.strictEqual(formatChargingMilliamps(0.15), "0 mA");
    assert.strictEqual(formatChargingMilliamps(NaN), "–");
    assert.strictEqual(formatChargingMilliamps(null), "–");
    assert.strictEqual(formatChargingMilliamps(undefined), "–");
});

// Only a charge-refused issue targeting the requested cell produces a status message;
// other parts and other issue kinds leave the cell row quiet.
test("rechargeStatus returns only the engine charge-refused message for the matching cell", () => {
    const issues = [
        { kind: "battery-drained", part: 2, message: "battery 2 is flat" },
        { kind: "charge-refused", part: 5, message: "alkaline cell cannot be recharged" },
    ];
    assert.strictEqual(rechargeStatus(issues, 5), "alkaline cell cannot be recharged");
    assert.strictEqual(rechargeStatus(issues, 2), "");
    assert.strictEqual(rechargeStatus([], 5), "");
});

// buildRecharge wires each flat cell at 10% SoC across its own 1.6 V supply and
// 1 ohm series resistor and fills the table row labels.
test("buildRecharge wires two flat cells with supplies and resistors and labels the rows", () => {
    const c = fakeCircuit();
    const doc = fakeDoc();
    const chargers = buildRecharge(c, doc);
    assert.deepStrictEqual(chargers, [
        { supply: 0, resistor: 1, cell: 2 },
        { supply: 3, resistor: 4, cell: 5 },
    ]);
    assert.strictEqual(c.calls.batteries.length, 2);
    assert.strictEqual(c.calls.resistors.length, 2);
    assert.strictEqual(c.calls.cellsAt.length, 2);
    c.calls.batteries.forEach((b) => assert.strictEqual(b.volts, 1.6));
    c.calls.resistors.forEach((r) => assert.strictEqual(r.ohms, 1.0));
    assert.deepStrictEqual(
        c.calls.cellsAt.map(({ chemistry, capacityAh, soc }) => [chemistry, capacityAh, soc]),
        [[1, 2.0, 0.1], [0, 2.5, 0.1]],
    );
    assert.strictEqual(doc.els["recharge-label-0"].textContent, "NiMH AA");
    assert.strictEqual(doc.els["recharge-label-1"].textContent, "Alkaline AA");
});

// updateRecharge fills charge, terminal voltage, charging current in mA, and
// engine status so alkaline shows charge-refused while NiMH stays quiet, and
// plots NiMH on line 1 and alkaline on line 2.
test("updateRecharge shows charge-refused on alkaline, keeps NiMH quiet, and plots voltages", () => {
    const c = fakeCircuit();
    const doc = fakeDoc();
    const chargers = [
        { supply: 0, resistor: 1, cell: 2 },
        { supply: 3, resistor: 4, cell: 5 },
    ];
    const parts = new Array(24).fill(0);
    parts[2 * 4] = 1.248;
    parts[2 * 4 + 1] = -0.352;
    parts[5 * 4] = 1.38;
    parts[5 * 4 + 1] = -0.22;
    const issues = [
        { kind: "charge-refused", part: 5, message: "alkaline cell refuses charging" },
    ];
    updateRecharge(c, chargers, parts, issues, doc);
    assert.deepStrictEqual(c.calls.plot1, [1.248]);
    assert.deepStrictEqual(c.calls.plot2, [1.38]);
    assert.strictEqual(doc.els["recharge-soc-0"].textContent, "29%");
    assert.strictEqual(doc.els["recharge-v-0"].textContent, "1.248 V");
    assert.strictEqual(doc.els["recharge-i-0"].textContent, "352 mA");
    assert.strictEqual(doc.els["recharge-status-0"].textContent, "");
    assert.strictEqual(doc.els["recharge-soc-1"].textContent, "10%");
    assert.strictEqual(doc.els["recharge-v-1"].textContent, "1.380 V");
    assert.strictEqual(doc.els["recharge-i-1"].textContent, "220 mA");
    assert.strictEqual(doc.els["recharge-status-1"].textContent, "alkaline cell refuses charging");
    assert.strictEqual(doc.els["recharge-clock"].textContent, "1:00");
});

// Circuit.prototype.cellAt forwards all five arguments to circuits_add_cell_at
// and throws SimbiguityError carrying Rust's error message on negative status.
test("Circuit cellAt forwards to circuits_add_cell_at and surfaces bridge errors", () => {
    const errBytes = new TextEncoder().encode("state of charge must be between 0 and 1");
    const memory = { buffer: new ArrayBuffer(256) };
    new Uint8Array(memory.buffer, 32, errBytes.length).set(errBytes);
    const Circuit = circuitClass({
        memory,
        circuits_new: () => 7,
        circuits_add_cell_at: (h, plus, minus, chem, cap, soc) => (
            soc >= 0 && soc <= 1
                ? h * 10000 + plus * 1000 + minus * 100 + chem * 10 + Math.round(cap * 2) + Math.round(soc * 10)
                : -4
        ),
        circuits_last_error_ptr: () => 32,
        circuits_last_error_len: () => errBytes.length,
    });
    const c = new Circuit();
    assert.strictEqual(c.cellAt(2, 3, 1, 2.0, 0.1), 72315);
    assert.throws(() => c.cellAt(2, 3, 1, 2.0, 1.5), SimbiguityError);
});
