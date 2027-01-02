export function getViewerElements() {
  return {
    copyrightYear: element("copyright-year", HTMLSpanElement),
    canvas: element("city-scene", HTMLCanvasElement),
    compass: element("compass", HTMLSpanElement),
    status: element("viewer-status", HTMLParagraphElement),
    heightSummary: element("height-summary", HTMLParagraphElement),
    sunTime: element("sun-time", HTMLInputElement),
    sunTimeLabel: element("sun-time-label", HTMLOutputElement),
    tileStats: element("tile-stats", HTMLParagraphElement),
    reset: element("reset-view", HTMLButtonElement),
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
