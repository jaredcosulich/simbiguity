import { boot } from "../../js/boot.js";
import { loadCircuits } from "../../js/engines/circuits.js";
import { loadCircuitsView } from "../../js/engines/circuits-view.js";
import { Integrator, loadPhysics } from "../../js/engines/physics.js";
import { createMeshUploader } from "../physics/mesh-upload.js";
import { WebGL2Executor } from "../../js/webgl2-executor.js";
import { flushAndAwaitFence } from "../../js/gl-pace.js";
import { renderLabels } from "../../js/plot-labels.js";
import { parseState, formatState, DEFAULT_STATE } from "./state.js";
import { PARAM_LIMITS, getPhysicsParams, getCircuitParams, getDerived } from "./mapping.js";
import { createAnalogiesLoop, stepAnalogiesOscillators, warmupAnalogies } from "./loop.js";
import { buildLayout } from "../circuit-lab/experiments.js";

const $ = id => document.getElementById(id);

const MAPPING_LABELS = {
  m: ["m", "L", "mass / inductance"],
  c: ["c", "R", "damping / resistance"],
  k: ["k", "1/C", "stiffness / inverse capacitance"],
  f0: ["F₀", "V₀", "drive amplitude"],
  omega: ["ω", "ω", "drive frequency"],
};

function buildMappingControls(currentState, onParamChange) {
  const controlsDiv = $("controls");
  const tbody = $("mapping-tbody");
  const sliders = {};
  for (const [key, limit] of Object.entries(PARAM_LIMITS)) {
    const tr = document.createElement("tr");
    tr.innerHTML = `<td>${MAPPING_LABELS[key][0]}</td><td>${MAPPING_LABELS[key][1]}</td><td id="val-${key}">${currentState[key]}</td>`;
    tbody.appendChild(tr);

    const label = document.createElement("label");
    label.innerText = MAPPING_LABELS[key][2];
    const input = document.createElement("input");
    input.type = "range";
    input.min = limit.min;
    input.max = limit.max;
    input.step = limit.step;
    input.value = currentState[key];

    input.addEventListener("input", e => {
      const v = parseFloat(e.target.value);
      currentState[key] = v;
      $(`val-${key}`).innerText = v.toString();
      onParamChange();
    });
    sliders[key] = input;
    label.appendChild(input);
    controlsDiv.appendChild(label);
  }
  return sliders;
}

function createAnalogiesRlcBoard(Circuit3D, circWasm, circExecutor, cp) {
  const layout = {
    nodeCount: 4,
    parts: [
      { kind: 7, a: 0, b: 1, x: 0, y: 0, waveform: 0, amplitude: cp.v0, frequency: cp.omega / (2 * Math.PI), phase: 0, offset: 0 },
      { kind: 10, a: 1, b: 2, x: 2, y: 0, h: cp.l },
      { kind: 8, a: 2, b: 3, x: 4, y: 0, r: cp.r },
      { kind: 9, a: 3, b: 0, x: 6, y: 0, f: cp.c },
    ],
    wires: [],
  };
  const buf = buildLayout(layout.nodeCount, layout.parts, layout.wires);
  const ptr = circWasm.circuits_view_mem_alloc(buf.length * 4);
  new Uint32Array(circWasm.memory.buffer, ptr, buf.length).set(buf);
  const handle = circWasm.circuits_view_new_from_layout(ptr, buf.length);
  circWasm.circuits_view_mem_free(ptr, buf.length * 4);
  if (handle === 0) {
    const utf8 = new TextDecoder();
    const errLen = circWasm.circuits_view_last_error_len();
    const errPtr = circWasm.circuits_view_last_error_ptr();
    const msg = utf8.decode(new Uint8Array(circWasm.memory.buffer, errPtr, errLen));
    throw new Error("circuits_view_new_from_layout failed: " + msg);
  }
  const circuit3D = new Circuit3D({ volts: 0, closed: false });
  circuit3D.free();
  circuit3D.handle = handle;
  circuit3D.setCamera(-45, 30, 15);
  for (const m of circuit3D.meshes()) circExecutor.uploadMesh(m.id, m.vertices, m.indices);
  return circuit3D;
}

async function drawAnalogiesPlot(circuit, circWasmCore, plotExecutor, width, height) {
  circuit.plotDraw(width, height, -1.0, 1.0);
  const count = circWasmCore.circuits_plot_mesh_count(circuit.handle);
  for (let i = 0; i < count; i++) {
    const vLen = circWasmCore.circuits_plot_mesh_vertices_len(circuit.handle, i);
    const vPtr = circWasmCore.circuits_plot_mesh_vertices_ptr(circuit.handle, i);
    const iLen = circWasmCore.circuits_plot_mesh_indices_len(circuit.handle, i);
    const iPtr = circWasmCore.circuits_plot_mesh_indices_ptr(circuit.handle, i);
    plotExecutor.uploadMesh(i, new Float32Array(circWasmCore.memory.buffer, vPtr, vLen), new Uint32Array(circWasmCore.memory.buffer, iPtr, iLen));
  }
  const plotCmds = new Uint32Array(circWasmCore.memory.buffer, circWasmCore.circuits_plot_commands_ptr(circuit.handle), circWasmCore.circuits_plot_commands_len(circuit.handle));
  await plotExecutor.executePaced(plotCmds);
  const labelsLen = circWasmCore.circuits_plot_labels_len(circuit.handle);
  if (labelsLen > 0) {
    const labelsPtr = circWasmCore.circuits_plot_labels_ptr(circuit.handle);
    const labelsStr = new TextDecoder().decode(new Uint8Array(circWasmCore.memory.buffer, labelsPtr, labelsLen));
    try {
      renderLabels($("plot-box"), JSON.parse(labelsStr));
    } catch {
      // Ignore malformed label JSON on transient frames.
    }
  }
}

async function main() {
  if (document.body?.dataset) document.body.dataset.ready = "false";
  const loadingBadge = document.createElement("p");
  loadingBadge.textContent = "Loading…";
  loadingBadge.style.cssText = "position:fixed;bottom:8px;right:12px;margin:0;font-size:12px;opacity:0.7;pointer-events:none;";
  document.body.appendChild(loadingBadge);

  const physCanvas = $("view-phys");
  const circCanvas = $("view-circ");
  const plotCanvas = $("view-plot");

  const physGl = physCanvas.getContext("webgl2", { antialias: true, preserveDrawingBuffer: true });
  const circGl = circCanvas.getContext("webgl2", { antialias: true, preserveDrawingBuffer: true });
  const plotGl = plotCanvas.getContext("webgl2", { antialias: true, preserveDrawingBuffer: true });

  const physExecutor = await WebGL2Executor.create(physGl);
  const physUploader = createMeshUploader(physExecutor);
  const circExecutor = await WebGL2Executor.create(circGl);
  const plotExecutor = await WebGL2Executor.create(plotGl);

  const { Circuit, bridge: { exports: circWasmCore } } = await loadCircuits(new URL("../../pkg/simbiguity_circuits_wasm.wasm", import.meta.url));
  const { World } = await loadPhysics(new URL("../../pkg/simbiguity_physics_wasm.wasm", import.meta.url));

  const { Circuit3D, bridge: { exports: circWasm } } = await loadCircuitsView(new URL("../../pkg/simbiguity_circuits_view_wasm.wasm", import.meta.url));

  let currentState = parseState(window.location.hash);

  buildMappingControls(currentState, () => {
    updateDerived();
    syncSimulationParams();
    window.history.replaceState(null, "", formatState(currentState));
  });

  function updateDerived() {
    const { w0, q } = getDerived(currentState);
    $("val-w0").innerText = w0.toFixed(3);
    $("val-q").innerText = q.toFixed(3);
  }
  updateDerived();

  // Create engines
  let physics = null;
  let circuit = null;
  let circuit3D = null;
  let chargeProbe = null;

  // Track components for updating
  let srcId, rId, lId, cId;

  function initEngines() {
    if (physics) physics.free();
    if (circuit) circuit.free();
    if (circuit3D) circuit3D.free();

    const p = getPhysicsParams(currentState);
    physics = World.drivenOscillator(p.m, p.k, p.c, p.f0, p.omega);
    physics.setIntegrator(Integrator.VELOCITY_VERLET);
    physUploader.sync(physics);

    const cp = getCircuitParams(currentState);
    circuit = new Circuit();
    const n0 = circuit.node();
    const n1 = circuit.node();
    const n2 = circuit.node();
    const n3 = circuit.node();
    
    // Series RLC for math and plot
    srcId = circuit.signal(n0, n1, 0, cp.v0, cp.omega / (2 * Math.PI), 0, 0);
    lId = circuit.inductor(n1, n2, cp.l);
    rId = circuit.resistor(n2, n3, cp.r);
    cId = circuit.capacitor(n3, n0, cp.c);

    circuit.setIntegrator(1); // trapezoidal
    chargeProbe = circuit.addProbe(2, cId, 1000);

    circuit3D = createAnalogiesRlcBoard(Circuit3D, circWasm, circExecutor, cp);
    warmupAnalogies({ physics, circuit, circuit3D, cp });
  }

  // Loop
  const dt = 1e-4;
  const frameDt = 1/60;
  const stepsPerFrame = Math.floor(frameDt / dt);

  const loop = createAnalogiesLoop({
    step() {
      stepAnalogiesOscillators({
        physics,
        circuit,
        circuit3D,
        cp: getCircuitParams(currentState),
        dt,
        steps: stepsPerFrame,
      });
    },
    async renderPhysics() {
      const physCmds = physics.encode(physCanvas.width, physCanvas.height);
      physUploader.sync(physics);
      await physExecutor.executePaced(physCmds);
      await flushAndAwaitFence(physGl);
    },
    async renderCircuit() {
      const cmds = circuit3D.frame(circCanvas.width, circCanvas.height);
      await circExecutor.executePaced(cmds);
      await flushAndAwaitFence(circGl);
    },
    async renderPlot() {
      await drawAnalogiesPlot(circuit, circWasmCore, plotExecutor, plotCanvas.width, plotCanvas.height);
      await flushAndAwaitFence(plotGl);
    },
    onFirstFrame() {
      loadingBadge.remove();
      if (document.body?.dataset) document.body.dataset.ready = "true";
    },
  });

  function syncSimulationParams() {
    loop.invalidate();
    const p = getPhysicsParams(currentState);
    physics.setDrivenOscillatorOmega(p.omega);
    physics.setDrivenOscillatorC(p.c);
    // mass and stiffness can't be easily mutated in standard physics wrapper,
    // but the plan says "one set of sliders drives both". If they change M or K,
    // we need to re-init. Let's just re-init for simplicity when they change M, K, or anything.
    initEngines();
  }

  initEngines();
  loop.start();
}

boot(main);
