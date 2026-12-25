export function PhysicsHeader() {
    const header = document.createElement('header');
    header.innerHTML = `
        <p class="crumb"><a href="../../">simbiguity</a> / demos</p>
        <h1>Physics Lab</h1>
        <p class="lede">Interactive rigid-body, pendulum, spring, orbit and cloth presets running in deterministic WebAssembly physics with live energy and momentum readouts.</p>
    `;
    return header;
}
