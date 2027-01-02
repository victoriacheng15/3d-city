import { startViewer } from "./rendering";
import { getViewerElements } from "./ui";

const ui = getViewerElements();
ui.copyrightYear.textContent = String(new Date().getFullYear());

startViewer(ui).catch((error: unknown) => {
  ui.status.hidden = false;
  ui.status.textContent = "Could not start the 3D viewer. Check that WebGL 2 and the Three.js CDN are available.";
  console.error(error);
});
