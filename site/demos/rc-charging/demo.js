import { boot } from "../../js/boot.js";
import { markReadyAfterFirstFrame } from "../../js/frame-pacer.js";
import { loadCircuits } from "../../js/engines/circuits.js";
import { renderLabels } from "../../js/plot-labels.js";
import { WebGL2Executor } from "../../js/webgl2-executor.js";
import { stateFromHash, fixedTimeFromHash, stepToFixedTime } from "./state.js";
import { presetStepSeconds, presetPlotRange } from "./torch.js";
import { buildTorches, updateTorches, showPresetReadouts } from "./torch-preset.js";
import { buildRecharge, updateRecharge } from "./recharge-preset.js";

function drawCircuitPlot(plotContainer, canvas, executor, c, w, preset) {
    const width = plotContainer.clientWidth;
    const height = plotContainer.clientHeight;
    if (!executor || width <= 0 || height <= 0) return;

    canvas.width = width * window.devicePixelRatio;
    canvas.height = height * window.devicePixelRatio;

    c.plotDraw(width, height, ...presetPlotRange(preset));

    const meshCount = w.circuits_plot_mesh_count(c.handle);
    for (let i = 0; i < meshCount; i++) {
        const vptr = w.circuits_plot_mesh_vertices_ptr(c.handle, i);
        const vlen = w.circuits_plot_mesh_vertices_len(c.handle, i);
        const iptr = w.circuits_plot_mesh_indices_ptr(c.handle, i);
        const ilen = w.circuits_plot_mesh_indices_len(c.handle, i);

        const vertices = new Float32Array(w.memory.buffer, vptr, vlen);
        const indices = new Uint32Array(w.memory.buffer, iptr, ilen);
        executor.uploadMesh(i, vertices, indices);
    }

    const cptr = w.circuits_plot_commands_ptr(c.handle);
    const clen = w.circuits_plot_commands_len(c.handle);
    const commands = new Uint32Array(w.memory.buffer, cptr, clen);
    try {
        executor.execute(commands);
    } catch (e) {
        // Ignore transient errors on the first frame before lines exist
    }

    const lptr = w.circuits_plot_labels_ptr(c.handle);
    const llen = w.circuits_plot_labels_len(c.handle);
    const utf8 = new TextDecoder();
    const labelsStr = utf8.decode(new Uint8Array(w.memory.buffer, lptr, llen));
    let labels = [];
    try { labels = JSON.parse(labelsStr); } catch (e) {}
    renderLabels(plotContainer, labels);
}

function buildRcCircuit(c, doc, isLC) {
    const n0 = c.node();
    const n1 = c.node();
    const n2 = c.node();
    const n3 = c.node();

    const bat = c.battery(n1, n0, 10.0);
    const sw = c.switch(n1, n2, true);
    const res = c.resistor(n2, n3, parseFloat(doc.getElementById('resistor').value));
    const cap = c.capacitor(n3, n0, parseFloat(doc.getElementById('capacitor').value));

    let ind, bulb;
    if (isLC) {
        ind = c.inductor(n2, n0, 1.0);
        c.setValue(res, 0.001); // minimal resistance
    } else {
        bulb = c.bulb(n3, n0, 6.0, 3.0);
    }

    c.setIntegrator(parseInt(doc.getElementById('integrator').value));
    return { bat, sw, res, cap, ind, bulb };
}

function updateRcReadouts(c, cap, parts, doc) {
    const vcap = parts[cap * 4];
    const icap = parts[cap * 4 + 1];

    // Push plot point
    c.plotPush(vcap || 0);

    doc.getElementById('vcap').textContent = (vcap || 0).toFixed(2);
    doc.getElementById('icap').textContent = (icap || 0).toFixed(3);

    const r = parseFloat(doc.getElementById('resistor').value);
    const capVal = parseFloat(doc.getElementById('capacitor').value);
    doc.getElementById('tau').textContent = (r * capVal).toFixed(3);
}

async function main() {
    const { Circuit, bridge: { exports: w } } = await loadCircuits(new URL("../../pkg/simbiguity_circuits_wasm.wasm", import.meta.url));
    
    // We need WebGL2 Executor for meshes
    const plotContainer = document.getElementById("plot-container");
    const canvas = document.createElement("canvas");
    canvas.style.width = "100%";
    canvas.style.height = "100%";
    plotContainer.appendChild(canvas);
    
    let executor;
    try {
        const gl = canvas.getContext('webgl2');
        executor = await WebGL2Executor.create(gl);;
    } catch (e) {
        console.error("WebGL2 error:", e);
        return;
    }

    let c;
    let cap, res, ind, sw, bat, bulb;
    // Torch preset: one { cell, bulb } per torch (see torch-preset.js).
    let torches = [];
    // Recharge preset: one { cell, supply, resistor } per charger (see recharge-preset.js).
    let chargers = [];
    let preset = "rc";
    let timerId = null;

    const setupPreset = (name) => {
        preset = name;
        const isLC = name === "lc";
        if (c) c.free();
        c = new Circuit();
        showPresetReadouts(document, name);
        if (name === "torch") {
            cap = res = ind = sw = bat = bulb = undefined;
            chargers = [];
            torches = buildTorches(c, document);
            return;
        }
        if (name === "recharge") {
            cap = res = ind = sw = bat = bulb = undefined;
            torches = [];
            chargers = buildRecharge(c, document);
            return;
        }
        torches = [];
        chargers = [];
        ({ bat, sw, res, cap, ind, bulb } = buildRcCircuit(c, document, isLC));
    };

    const initial = stateFromHash(window.location.hash);
    const fixedTime = fixedTimeFromHash(window.location.hash);
    document.getElementById('preset').value = initial.preset;
    setupPreset(initial.preset);

    let dt = 0.016;

    const stepOnce = (stepSec) => {
        const { parts, issues } = c.step(stepSec);
        if (!parts) return;
        if (preset === "torch") updateTorches(c, torches, parts, issues, document);
        else if (preset === "recharge") updateRecharge(c, chargers, parts, issues, document);
        else updateRcReadouts(c, cap, parts, document);
    };

    const updateReadouts = () => {
        const speed = parseFloat(document.getElementById('speed').value);
        stepOnce(presetStepSeconds(preset, speed, dt));
        drawCircuitPlot(plotContainer, canvas, executor, c, w, preset);
    };

    const startLoop = () => {
        if (timerId === null) timerId = setInterval(updateReadouts, 16);
    };

    document.getElementById('preset').onchange = e => {
        setupPreset(e.target.value);
        updateReadouts();
        startLoop();
    };
    document.getElementById('speed').oninput = e => {
        document.getElementById('speed-label').textContent = e.target.value;
    };
    document.getElementById('integrator').onchange = e => {
        c.setIntegrator(parseInt(e.target.value));
    };
    document.getElementById('resistor').oninput = e => {
        if (res !== undefined) c.setValue(res, parseFloat(e.target.value));
    };
    document.getElementById('capacitor').oninput = e => {
        if (cap !== undefined) c.setValue(cap, parseFloat(e.target.value));
    };
    document.getElementById('toggle').onclick = () => {
        if (sw !== undefined) c.toggle(sw);
    };
    document.getElementById('reset').onclick = () => {
        setupPreset(document.getElementById('preset').value);
        updateReadouts();
        startLoop();
    };

    if (fixedTime !== null && (preset === "torch" || preset === "recharge")) {
        stepToFixedTime(stepOnce, fixedTime);
        drawCircuitPlot(plotContainer, canvas, executor, c, w, preset);
        markReadyAfterFirstFrame();
    } else {
        updateReadouts();
        markReadyAfterFirstFrame();
        startLoop();
    }
}

boot(main);
