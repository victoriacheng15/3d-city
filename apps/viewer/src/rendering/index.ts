import { createStreamingView } from "./streaming";
import { createTileStreamer, type TileManifest, type TileSpec } from "../tiles";
import { mergeBuildings } from "./batching";
import { sunPosition } from "../lighting";
import type { getViewerElements } from "../ui";

type ViewerElements = ReturnType<typeof getViewerElements>;

interface FootprintManifest {
  buildings: number;
  tiles: TileSpec[];
}

const cityUrl = new URL("./cities/vancouver/", document.baseURI);
const coverageUrl = new URL("tiles/", cityUrl);
const footprintUrl = new URL("footprints/", cityUrl);
const coverageBudgetBytes = 16 * 1024 * 1024;
const footprintBudgetBytes = 96 * 1024 * 1024;
const numberFormat = new Intl.NumberFormat();

function loadModule(specifier: string) {
  return import(/* @vite-ignore */ specifier);
}

export async function startViewer(ui: ViewerElements) {
  const [outlineResponse, heightResponse] = await Promise.all(
    [footprintUrl, coverageUrl].map((url) => fetch(new URL("manifest.json", url))),
  );
  const isManifest = (response: Response) =>
    response.ok && response.headers.get("content-type")?.includes("application/json");
  if (!isManifest(outlineResponse)) {
    ui.status.textContent = "Vancouver footprints are unavailable. Check that the footprint manifest is included in the site build.";
    return;
  }
  const outlines: FootprintManifest = await outlineResponse.json();
  const manifest: TileManifest = isManifest(heightResponse)
    ? await heightResponse.json()
    : { tiles: [], coverage: { lidarDerived: 0, placeholders: 0 } };

  const [three, { GLTFLoader }, { OrbitControls }, geometryUtils] = await Promise.all([
    loadModule("three"),
    loadModule("three/addons/loaders/GLTFLoader.js"),
    loadModule("three/addons/controls/OrbitControls.js"),
    loadModule("three/addons/utils/BufferGeometryUtils.js"),
  ]);

  const renderer = new three.WebGLRenderer({ canvas: ui.canvas, antialias: true });
  const scene = new three.Scene();
  scene.background = new three.Color("#dfeaf0");

  void fetch(new URL("green-spaces.json", cityUrl)).then(async (response) => {
    if (!isManifest(response)) return;
    const areas: [number, number][][][] = await response.json();
    const positions: number[] = [];
    const indices: number[] = [];
    for (const area of areas) {
      const [outline, ...holes] = area.map((ring) => ring.map(([x, z]) => new three.Vector2(x, z)));
      const triangles: number[][] = three.ShapeUtils.triangulateShape(outline, holes);
      const offset = positions.length / 3;
      for (const point of [outline, ...holes].flat()) positions.push(point.x, 0, point.y);
      for (const triangle of triangles) {
        for (const index of triangle) indices.push(offset + index);
      }
    }
    const geometry = new three.BufferGeometry();
    geometry.setAttribute("position", new three.Float32BufferAttribute(positions, 3));
    geometry.setIndex(indices);
    const material = new three.MeshBasicMaterial({
      color: "#a3c69b",
      side: three.DoubleSide,
      depthWrite: false,
    });
    const greenSpaces = new three.Mesh(geometry, material);
    greenSpaces.renderOrder = -1;
    scene.add(greenSpaces);
  }).catch((error) => console.error("Could not load green spaces.", error));

  const camera = new three.PerspectiveCamera(44, 1, 2, 90000);
  const controls = new OrbitControls(camera, ui.canvas);
  controls.minDistance = 55;
  controls.maxDistance = 30000;
  controls.maxPolarAngle = Math.PI / 2 - .04;
  controls.listenToKeyEvents(ui.canvas);

  function updateCompass() {
    ui.compass.style.setProperty("--north-angle", `${controls.getAzimuthalAngle()}rad`);
  }
  controls.addEventListener("change", updateCompass);

  const sky = new three.HemisphereLight("#f5faff", "#869aa7");
  const sun = new three.DirectionalLight("#fff3df");
  scene.add(sky, sun);

  function updateSunlight() {
    const minutes = ui.sunTime.valueAsNumber;
    const { direction, elevationDegrees } = sunPosition(minutes);
    const daylight = Math.min(1, Math.max(0, elevationDegrees / 12));
    sun.position.set(...direction).multiplyScalar(750);
    sun.intensity = 2.5 * daylight;
    sky.intensity = .45 + 1.2 * daylight;
    ui.sunTimeLabel.value = [Math.floor(minutes / 60), minutes % 60]
      .map((value) => String(value).padStart(2, "0")).join(":");
  }

  updateSunlight();
  ui.sunTime.addEventListener("input", updateSunlight);

  function resize() {
    const width = Math.max(1, ui.canvas.clientWidth);
    const height = Math.max(1, ui.canvas.clientHeight);
    renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
    renderer.setSize(width, height, false);
    camera.aspect = width / height;
    camera.updateProjectionMatrix();
  }

  resize();
  const observer = new ResizeObserver(resize);
  observer.observe(ui.canvas);

  function resetView() {
    const verticalHalfAngle = camera.fov * Math.PI / 360;
    const halfAngle = Math.min(verticalHalfAngle, Math.atan(Math.tan(verticalHalfAngle) * camera.aspect));
    const distance = 360 / Math.sin(halfAngle);
    controls.target.set(0, 0, 0);
    camera.position.set(.32, .87, .37).normalize().multiplyScalar(distance).add(controls.target);
    controls.update();
    ui.sunTime.value = ui.sunTime.defaultValue;
    updateSunlight();
  }

  resetView();
  updateCompass();
  ui.reset.disabled = false;
  ui.sunTime.disabled = false;
  ui.reset.addEventListener("click", resetView);
  ui.heightSummary.textContent = [
    `${numberFormat.format(outlines.buildings)} building outlines (2015)`,
    `${numberFormat.format(manifest.coverage.lidarDerived)} with heights from laser scans`,
  ].join(" · ");

  const loader = new GLTFLoader();
  const { tiles, streamer, budgetKiB } = createStreamingView(
    async (data) => {
      const model = await loader.parseAsync(data, coverageUrl.href);
      const flatOnly: { removeFromParent(): void; geometry: { dispose(): void } }[] = [];
      model.scene.traverse((node: (typeof flatOnly)[number] & {
        isMesh?: boolean;
        userData: { heightSource?: string };
      }) => {
        if (node.isMesh && node.userData.heightSource !== "lidar_derived") flatOnly.push(node);
      });
      for (const node of flatOnly) {
        node.removeFromParent();
        node.geometry.dispose();
      }
      const group = new three.Group();
      for (const { geometry, material } of mergeBuildings(
        model.scene, geometryUtils.deinterleaveGeometry, geometryUtils.mergeGeometries,
      )) {
        group.add(new three.Mesh(geometry, material));
      }
      model.scene.traverse((node: { isMesh?: boolean; geometry: { dispose(): void } }) => {
        if (node.isMesh) node.geometry.dispose();
      });
      return { scene: group };
    },
    scene, manifest, coverageUrl, coverageBudgetBytes,
  );

  const outlineMaterial = new three.LineBasicMaterial({ color: "#526b76" });
  const footprintStreamer = createTileStreamer(async (tile, signal) => {
    const response = await fetch(new URL(tile.file, footprintUrl), { signal });
    if (!response.ok) throw new Error(`Could not load footprint chunk ${tile.id}`);
    const data = new DataView(await response.arrayBuffer());
    signal.throwIfAborted();
    const positions = new Float32Array(data.byteLength / 4 * 3);
    for (let vertex = 0; vertex < positions.length / 3; vertex++) {
      positions[vertex * 3] = data.getInt16(vertex * 4, true) / 2;
      positions[vertex * 3 + 2] = data.getInt16(vertex * 4 + 2, true) / 2;
    }
    const geometry = new three.BufferGeometry();
    geometry.setAttribute("position", new three.BufferAttribute(positions, 3));
    const edges = new three.LineSegments(geometry, outlineMaterial);
    edges.visible = false;
    scene.add(edges);
    return {
      show(visible) { edges.visible = visible; },
      dispose() {
        scene.remove(edges);
        geometry.dispose();
      },
    };
  }, footprintBudgetBytes);

  const makeBoxes = (specs: TileSpec[]) => specs.map((tile) => ({
    tile,
    bounds: new three.Box3(new three.Vector3(...tile.min), new three.Vector3(...tile.max)),
  }));
  const footprintBoxes = makeBoxes(outlines.tiles);
  const lidarBoxes = makeBoxes(tiles);
  const frustum = new three.Frustum();
  const viewProjection = new three.Matrix4();
  let lastUpdate = -Infinity;
  let frameCount = 0;
  let windowStartedAt = performance.now();

  renderer.setAnimationLoop((now: number) => {
    controls.update();
    if (now - lastUpdate >= 100) {
      lastUpdate = now;
      camera.updateMatrixWorld();
      viewProjection.multiplyMatrices(camera.projectionMatrix, camera.matrixWorldInverse);
      frustum.setFromProjectionMatrix(viewProjection);
      const visibleTiles = (boxes: ReturnType<typeof makeBoxes>) => boxes
        .filter(({ bounds }) => frustum.intersectsBox(bounds))
        .map(({ tile, bounds }) => ({ tile, distance: bounds.distanceToPoint(controls.target) }))
        .sort((a, b) => a.distance - b.distance);
      footprintStreamer.update(visibleTiles(footprintBoxes).map(({ tile }) => tile));
      const priority = visibleTiles(lidarBoxes).filter(({ distance }) => distance < 1250);
      streamer.update(priority.map(({ tile }) => tile));

      const stats = streamer.stats;
      const flat = footprintStreamer.stats;
      const message = `Footprint chunks ${flat.visible}/${flat.needed} · 3D tiles ${stats.visible}/${stats.needed} · ~${Math.round(stats.geometryBytes / 1024)} / ${budgetKiB} KiB 3D geometry`;
      const status = stats.failed || flat.failed ? `${message} · Tile load failed` : message;
      if (ui.tileStats.textContent !== status) ui.tileStats.textContent = status;
      ui.tileStats.hidden = false;
      ui.status.hidden = flat.visible + stats.visible > 0 || flat.needed + stats.needed === 0;
      ui.status.textContent = flat.failed ? "Some footprint chunks could not load." : "Loading buildings…";
    }

    renderer.render(scene, camera);
    frameCount++;
    if (now - windowStartedAt >= 500) {
      const { calls, triangles } = renderer.info.render;
      ui.fps.textContent = numberFormat.format(Math.round(1000 * frameCount / (now - windowStartedAt)));
      ui.drawCalls.textContent = numberFormat.format(calls);
      ui.triangles.textContent = numberFormat.format(triangles);
      windowStartedAt = now;
      frameCount = 0;
    }
  });

  window.addEventListener("pagehide", () => {
    streamer.dispose();
    footprintStreamer.dispose();
  });
}
