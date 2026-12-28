import { parseState, formatState, onlyWindChanged } from './state.js';
import { WebGL2Executor } from '../../js/webgl2-executor.js';
import { loadPhysics } from '../../js/engines/physics.js';
import { createDemoWorld, applyDemoParams, advanceWorldToTime } from './physics.js';
import { PhysicsHeader } from './components/header.js';
import { SimulationView } from './components/simulation-view.js';
import { PhysicsControls } from './components/controls.js';
import { PhysicsReadouts } from './components/readouts.js';
import { EnergyChart } from './components/energy-chart.js';
import { startPhysicsLoop } from './loop.js';
import { createPhysicsSoundController } from './sound.js';

export async function setupUI() {
    if (document.body?.dataset) document.body.dataset.ready = 'false';
    const loadingBadge = document.createElement('p');
    loadingBadge.textContent = 'Loading…';
    loadingBadge.style.cssText = 'position:fixed;bottom:8px;right:12px;margin:0;font-size:12px;opacity:0.7;pointer-events:none;';
    document.body.appendChild(loadingBadge);

    document.body.appendChild(PhysicsHeader());
    const mainEl = document.createElement('main');
    mainEl.className = 'stage';
    document.body.appendChild(mainEl);

    const { container: canvasContainer, canvas } = SimulationView();
    mainEl.appendChild(canvasContainer);

    const panel = document.createElement('aside');
    panel.className = 'panel';
    mainEl.appendChild(panel);

    let state = parseState(window.location.hash);
    const sound = createPhysicsSoundController();
    const { container: controlsContainer, sync: syncControls, syncSound } = PhysicsControls(
        state,
        (newState) => {
            window.location.hash = formatState(newState);
        },
        () => {
            syncUI(); 
        },
        () => {
            navigator.clipboard.writeText(window.location.href);
            alert('URL copied to clipboard');
        },
        () => {
            void sound.toggle().then((active) => {
                syncSound(active);
            });
        }
    );
    syncSound(false);
    panel.appendChild(controlsContainer);

    const readouts = PhysicsReadouts();
    panel.appendChild(readouts.container);

    const energyChart = EnergyChart();
    panel.appendChild(energyChart);

    const { World } = await loadPhysics(new URL("../../pkg/simbiguity_physics_wasm.wasm", import.meta.url));
    const executor = await WebGL2Executor.create(canvas.getContext('webgl2', { antialias: true, preserveDrawingBuffer: true }));

    let physics = null;

    function syncUI() {
        const previous = state;
        state = parseState(window.location.hash);
        syncControls(state);

        if (physics && onlyWindChanged(previous, state)) {
            physics.setWind(state.wind ?? 0);
            return;
        }

        if (physics) {
            physics.free();
        }
        physics = createDemoWorld(World, state.preset);
        applyDemoParams(physics, state);
        advanceWorldToTime(physics, state.preset, state.t);
    }

    window.addEventListener('hashchange', syncUI);
    syncUI();

    startPhysicsLoop(
        () => physics,
        executor,
        canvas,
        () => state,
        readouts,
        () => {
            loadingBadge.remove();
            if (document.body?.dataset) document.body.dataset.ready = 'true';
        },
        energyChart,
        sound
    );
}
