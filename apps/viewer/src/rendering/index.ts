import { createStreamingView } from "./streaming";
import type { TileManifest } from "../tiles";
import { mergeBuildings } from "./batching";
import { sunlightDate, sunPosition } from "../lighting";
import { orbitDurationMs, orbitPosition } from "../camera";
import { downloadResult, summarizeFrames } from "../performance";
import type { getViewerElements } from "../ui";

type ViewerElements = ReturnType<typeof getViewerElements>;
type RenderMode = "individual" | "batched";
type ModeResult = ReturnType<typeof summarizeFrames> & {
  maxDrawCalls: number;
  maxTriangles: number;
};

const cityAssetUrl = new URL("./cities/vancouver/", document.baseURI);
const assetUrl = new URL("downtown-sample.glb", cityAssetUrl).href;
const numberFormat = new Intl.NumberFormat();

function loadModule(specifier: string) {
  return import(/* @vite-ignore */ specifier);
}

export async function startViewer(ui: ViewerElements) {
  const [three, { GLTFLoader }, { OrbitControls }] = await Promise.all([
    loadModule("three"),
    loadModule("three/addons/loaders/GLTFLoader.js"),
    loadModule("three/addons/controls/OrbitControls.js"),
  ]);

  const renderer = new three.WebGLRenderer({ canvas: ui.canvas, antialias: true });
  const scene = new three.Scene();
  scene.background = new three.Color("#dfeaf0");
  const camera = new three.PerspectiveCamera(44, 1, 1, 3000);
  camera.position.set(...orbitPosition(0));

  const controls = new OrbitControls(camera, ui.canvas);
  controls.minDistance = 55;
  controls.maxDistance = 1600;
  controls.maxPolarAngle = Math.PI / 2 - .04;
  controls.listenToKeyEvents(ui.canvas);
  controls.update();
  controls.saveState();

  renderer.shadowMap.enabled = true;
  const sky = new three.HemisphereLight("#f5faff", "#869aa7");
  const sun = new three.DirectionalLight("#fff3df");
  sun.shadow.mapSize.set(2048, 2048);
  Object.assign(sun.shadow.camera, {
    left: -420, right: 420, top: 420, bottom: -420, near: 1, far: 1400,
  });
  sun.shadow.camera.updateProjectionMatrix();
  sun.shadow.normalBias = 0.3;
  sun.shadow.bias = -0.0002;
  scene.add(sky, sun);

  function updateSunlight() {
    const minutes = ui.sunTime.valueAsNumber;
    const { direction, elevationDegrees } = sunPosition(minutes);
    const aboveHorizon = elevationDegrees > 0;
    const daylight = Math.min(1, Math.max(0, elevationDegrees / 12));
    sun.position.set(...direction).multiplyScalar(750);
    sun.intensity = 2.5 * daylight;
    sun.castShadow = aboveHorizon && ui.showShadows.checked;
    sky.intensity = .45 + 1.2 * daylight;
    ui.sunTimeLabel.value = [Math.floor(minutes / 60), minutes % 60]
      .map((value) => String(value).padStart(2, "0")).join(":");
  }

  updateSunlight();
  ui.sunTime.addEventListener("input", updateSunlight);
  ui.showShadows.addEventListener("change", updateSunlight);
  const ground = new three.Mesh(
    new three.PlaneGeometry(500, 500),
    new three.MeshStandardMaterial({ color: "#a8bbc2", roughness: 1 }),
  );
  ground.rotation.x = -Math.PI / 2;
  ground.position.y = -.05;
  ground.receiveShadow = true;
  scene.add(ground);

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
  ui.reset.disabled = false;
  ui.sunTime.disabled = false;
  ui.showShadows.disabled = false;
  ui.reset.addEventListener("click", () => {
    controls.reset();
    ui.sunTime.value = ui.sunTime.defaultValue;
    ui.showShadows.checked = ui.showShadows.defaultChecked;
    updateSunlight();
  });

  const loader = new GLTFLoader();
  let frameCount = 0;
  let windowStartedAt = performance.now();

  function updateCounters(now: number) {
    frameCount++;
    if (now - windowStartedAt < 500) return;
    const { calls, triangles } = renderer.info.render;
    ui.fps.textContent = numberFormat.format(Math.round(1000 * frameCount / (now - windowStartedAt)));
    ui.drawCalls.textContent = numberFormat.format(calls);
    ui.triangles.textContent = numberFormat.format(triangles);
    windowStartedAt = now;
    frameCount = 0;
  }

  function showCoverage(coverage: TileManifest["coverage"]) {
    ui.heightSummary.textContent =
      `500 × 500 m · 2015 footprints · ${coverage.lidarDerived} LiDAR-derived heights · ${coverage.placeholders} ${coverage.placeholders === 1 ? "placeholder" : "placeholders"}`;
  }

  if (new URLSearchParams(location.search).get("mode") === "streaming") {
    ui.streamingLink.href = location.pathname;
    ui.streamingLink.textContent = "Compare rendering modes";
    ui.baseline.hidden = true;
    ui.renderMode.hidden = true;
    ui.renderModeLabel.hidden = true;
    ui.tileStats.hidden = false;

    const baseUrl = new URL("tiles/", cityAssetUrl);
    const response = await fetch(new URL("manifest.json", baseUrl));
    if (!response.ok) throw new Error("Could not load the tile manifest.");
    const manifest: TileManifest = await response.json();
    const { tiles, streamer, coverage, budgetKiB } = createStreamingView(
      (data) => loader.parseAsync(data, baseUrl.href), scene, manifest, baseUrl,
    );
    showCoverage(coverage);

    const boxes = tiles.map((tile) => ({
      tile,
      bounds: new three.Box3(new three.Vector3(...tile.min), new three.Vector3(...tile.max)),
    }));
    const frustum = new three.Frustum();
    const viewProjection = new three.Matrix4();
    let lastUpdate = -Infinity;
    windowStartedAt = performance.now();
    renderer.setAnimationLoop((now: number) => {
      controls.update();
      if (now - lastUpdate >= 100) {
        lastUpdate = now;
        camera.updateMatrixWorld();
        viewProjection.multiplyMatrices(camera.projectionMatrix, camera.matrixWorldInverse);
        frustum.setFromProjectionMatrix(viewProjection);
        const priority = boxes
          .filter(({ bounds }) => frustum.intersectsBox(bounds))
          .sort((a, b) => a.bounds.distanceToPoint(controls.target) - b.bounds.distanceToPoint(controls.target))
          .map(({ tile }) => tile);
        streamer.update(priority);

        const stats = streamer.stats;
        const message = `Tiles visible ${stats.visible}/${stats.needed} · ${stats.resident} in memory · ~${Math.round(stats.geometryBytes / 1024)} / ${budgetKiB} KiB geometry`;
        const status = stats.failed ? `${message} · Tile load failed` : message;
        if (ui.tileStats.textContent !== status) ui.tileStats.textContent = status;
        ui.status.hidden = stats.visible > 0 || stats.needed === 0;
        ui.status.textContent = stats.failed ? "Some tiles could not load." : "Loading visible tiles…";
      }
      renderer.render(scene, camera);
      updateCounters(now);
    });
    // Abort pending requests and release resident geometries when leaving this page.
    window.addEventListener("pagehide", () => streamer.dispose());
    return;
  }

  const model = await loader.loadAsync(assetUrl).catch((error: unknown) => {
    renderer.dispose();
    controls.dispose();
    ui.status.textContent = "Could not load the downtown Vancouver sample.";
    console.error(error);
  });
  if (!model) return;
  const buildings = model.scene;
  scene.add(buildings);
  const coverage = { lidarDerived: 0, placeholders: 0 };
  buildings.traverse((node: {
    isMesh?: boolean;
    castShadow: boolean;
    receiveShadow: boolean;
    userData: { heightSource?: string };
  }) => {
    if (node.isMesh) {
      node.castShadow = true;
      node.receiveShadow = true;
    }
    if (node.userData.heightSource === "lidar_derived") coverage.lidarDerived++;
    if (node.userData.heightSource === "estimated") coverage.placeholders++;
  });
  showCoverage(coverage);

  renderer.render(scene, camera);
  const firstSceneMs = performance.now();
  ui.status.hidden = true;

  const batched = new three.Group();
  batched.visible = false;
  scene.add(batched);

  function showMode(mode: RenderMode) {
    buildings.visible = mode === "individual";
    batched.visible = mode === "batched";
    ui.renderMode.value = mode;
  }

  let report: object | undefined;
  let run: {
    mode: RenderMode;
    startedAt?: number;
    previousAt?: number;
    frameTimes: number[];
    maxDrawCalls: number;
    maxTriangles: number;
    width: number;
    height: number;
    previousMode: RenderMode;
    individual?: ModeResult;
  } | undefined;

  function endRun() {
    if (run) showMode(run.previousMode);
    run = undefined;
    controls.enabled = true;
    ui.reset.disabled = false;
    ui.baseline.disabled = false;
    ui.sunTime.disabled = false;
    ui.showShadows.disabled = false;
    ui.renderMode.disabled = false;
  }

  function cancelRun(message: string) {
    if (!run) return;
    endRun();
    ui.result.textContent = message;
  }

  document.addEventListener("visibilitychange", () => {
    if (document.hidden) cancelRun("Comparison canceled when the tab was hidden.");
  });

  ui.baseline.addEventListener("click", () => {
    report = undefined;
    ui.download.hidden = true;
    ui.result.hidden = false;
    ui.result.textContent = "Measuring individual buildings, then batched geometry (12 seconds each)…";
    ui.reset.disabled = true;
    ui.baseline.disabled = true;
    ui.sunTime.disabled = true;
    ui.showShadows.disabled = true;
    ui.renderMode.disabled = true;
    controls.reset();
    controls.enabled = false;
    run = {
      mode: "individual",
      previousMode: ui.renderMode.value === "batched" ? "batched" : "individual",
      frameTimes: [],
      maxDrawCalls: 0,
      maxTriangles: 0,
      width: ui.canvas.width,
      height: ui.canvas.height,
    };
    showMode("individual");
  });
  ui.download.addEventListener("click", () => {
    if (report) downloadResult(report);
  });

  windowStartedAt = performance.now();
  renderer.setAnimationLoop((now: number) => {
    if (run && (run.width !== ui.canvas.width || run.height !== ui.canvas.height)) {
      cancelRun("Comparison canceled because the viewport changed.");
    }

    if (run) {
      run.startedAt ??= now;
      camera.position.set(...orbitPosition(Math.min(1, (now - run.startedAt) / orbitDurationMs)));
      camera.lookAt(0, 0, 0);
    } else {
      controls.update();
    }

    renderer.render(scene, camera);
    const { calls, triangles } = renderer.info.render;
    if (run && run.startedAt !== undefined) {
      if (run.previousAt !== undefined && now > run.previousAt) {
        run.frameTimes.push(now - run.previousAt);
        run.maxDrawCalls = Math.max(run.maxDrawCalls, calls);
        run.maxTriangles = Math.max(run.maxTriangles, triangles);
      }
      run.previousAt = now;
      if (now - run.startedAt >= orbitDurationMs && run.frameTimes.length > 0) {
        const result = {
          ...summarizeFrames(run.frameTimes),
          maxDrawCalls: run.maxDrawCalls,
          maxTriangles: run.maxTriangles,
        };

        if (run.mode === "individual") {
          run = {
            ...run, mode: "batched", individual: result, startedAt: undefined,
            previousAt: undefined, frameTimes: [], maxDrawCalls: 0, maxTriangles: 0,
          };
          showMode("batched");
        } else if (run.individual) {
          const individual = run.individual;
          report = {
            scenario: "vancouver-orbit-v1",
            heightCoverage: coverage,
            lighting: {
              date: sunlightDate,
              timezone: "America/Vancouver",
              localMinutes: ui.sunTime.valueAsNumber,
              shadows: sun.castShadow,
            },
            date: new Date().toISOString(),
            browser: navigator.userAgent,
            cssViewport: [ui.canvas.clientWidth, ui.canvas.clientHeight],
            drawingBuffer: [run.width, run.height],
            devicePixelRatio: window.devicePixelRatio,
            rendererPixelRatio: renderer.getPixelRatio(),
            firstSceneMs,
            individual,
            batched: result,
          };
          const describe = (mode: ModeResult) =>
            `${mode.averageFps.toFixed(1)} FPS, ${mode.p95Ms.toFixed(1)} ms p95, ${mode.maxDrawCalls} draw calls, ${numberFormat.format(mode.maxTriangles)} triangles`;
          ui.result.textContent =
            `Individual: ${describe(individual)}. Batched: ${describe(result)}.`;
          ui.download.hidden = false;
          endRun();
        }
      }
    }

    updateCounters(now);
  });
  // Prepare the optional batch after the original scene is visible.
  try {
    const { deinterleaveGeometry, mergeGeometries } =
      await loadModule("three/addons/utils/BufferGeometryUtils.js");
    for (const { geometry, material } of mergeBuildings(buildings, deinterleaveGeometry, mergeGeometries)) {
      const mesh = new three.Mesh(geometry, material);
      mesh.castShadow = true;
      mesh.receiveShadow = true;
      batched.add(mesh);
    }
    if (batched.children.length === 0) throw new Error("The scene has no building meshes.");
    ui.baseline.disabled = false;
    ui.renderMode.disabled = false;
    ui.renderMode.addEventListener("change", () => showMode(
      ui.renderMode.value === "batched" ? "batched" : "individual",
    ));
  } catch (error) {
    ui.result.hidden = false;
    ui.result.textContent = "Batched geometry is unavailable. Individual buildings are still visible.";
    console.error(error);
  }

}
