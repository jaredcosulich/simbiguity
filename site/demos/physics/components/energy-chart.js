export function EnergyChart() {
    const canvas = document.createElement('canvas');
    canvas.id = 'chart';
    canvas.width = 300;
    canvas.height = 84;
    canvas.setAttribute('aria-label', 'Mechanical energy history');
    return canvas;
}
