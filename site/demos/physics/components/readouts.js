export function PhysicsReadouts() {
    const container = document.createElement('div');
    container.id = 'readouts';

    container.innerHTML = `
         <div>Sim Time: <strong id="sim-time">0.00</strong>s</div>
         <div>Step Time: <strong id="step-time">0.00</strong>ms</div>
         <div>Momentum: <strong id="momentum">0.00</strong></div>
         <div>FPS: <strong id="fps">60</strong></div>
    `;

    const simTimeEl = container.querySelector('#sim-time');
    const stepTimeEl = container.querySelector('#step-time');
    const momentumEl = container.querySelector('#momentum');
    const fpsEl = container.querySelector('#fps');

    return {
        container,
        update: (simTime, stepTime, momentum) => {
            simTimeEl.textContent = simTime.toFixed(2);
            stepTimeEl.textContent = stepTime.toFixed(2);
            momentumEl.textContent = momentum.toFixed(2);
        },
        updateFps: (fps) => {
            fpsEl.textContent = fps;
        },
        updateEnergy: (e) => {
            let energyDisplay = container.querySelector('#energy');
            if (!energyDisplay) {
                energyDisplay = document.createElement('div');
                energyDisplay.id = 'energy';
                container.appendChild(energyDisplay);
            }
            energyDisplay.innerText = `KE: ${e.kinetic.toFixed(2)}, PE(g): ${e.potential_gravity.toFixed(2)}, PE(s): ${e.potential_spring.toFixed(2)}, Total: ${e.total.toFixed(2)}`;
        },
        updateChaosAngle: (logDiff) => {
            let diffDisplay = container.querySelector('#angle-diff');
            if (logDiff === null) {
                if (diffDisplay) diffDisplay.remove();
                return;
            }
            if (!diffDisplay) {
                diffDisplay = document.createElement('div');
                diffDisplay.id = 'angle-diff';
                container.appendChild(diffDisplay);
            }
            diffDisplay.textContent = `Chaos Angle Diff (log10 rad): ${logDiff}`;
        },
        updateFlipInterval: (text) => {
            let flipDisplay = container.querySelector('#flip-interval');
            if (text === null) {
                if (flipDisplay) flipDisplay.remove();
                return;
            }
            if (!flipDisplay) {
                flipDisplay = document.createElement('div');
                flipDisplay.id = 'flip-interval';
                container.appendChild(flipDisplay);
            }
            flipDisplay.textContent = text;
        }
    };
}
