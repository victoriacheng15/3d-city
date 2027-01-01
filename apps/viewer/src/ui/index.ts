export function getViewerElements() {
  return {
    canvas: element("city-scene", HTMLCanvasElement),
    status: element("viewer-status", HTMLParagraphElement),
    heightSummary: element("height-summary", HTMLParagraphElement),
    sunTime: element("sun-time", HTMLInputElement),
    sunTimeLabel: element("sun-time-label", HTMLOutputElement),
    showShadows: element("show-shadows", HTMLInputElement),
    streamingLink: element("streaming-link", HTMLAnchorElement),
    tileStats: element("tile-stats", HTMLParagraphElement),
    renderModeLabel: element("render-mode-label", HTMLLabelElement),
    renderMode: element("render-mode", HTMLSelectElement),
    reset: element("reset-view", HTMLButtonElement),
    baseline: element("run-baseline", HTMLButtonElement),
    download: element("download-baseline", HTMLButtonElement),
    result: element("baseline-result", HTMLParagraphElement),
    fps: element("fps", HTMLElement),
    drawCalls: element("draw-calls", HTMLElement),
    triangles: element("triangles", HTMLElement),
  };
}

function element<T extends HTMLElement>(
  id: string,
  type: { new (): T },
): T {
  const node = document.getElementById(id);
  if (!(node instanceof type)) throw new Error(`Missing viewer element: ${id}`);
  return node;
}
