export function SimulationView() {
    const container = document.createElement('div');
    container.id = 'canvas-container';
    const canvas = document.createElement('canvas');
    canvas.id = 'view';
    canvas.width = 960;
    canvas.height = 600;
    container.appendChild(canvas);
    return { container, canvas };
}
