import { sunlightDate, sunPosition } from "../lighting";
import { orbitDurationMs, orbitPosition } from "../camera";
import { downloadResult, summarizeFrames } from "../performance";
import type { getViewerElements } from "../ui";

type ViewerElements = ReturnType<typeof getViewerElements>;

const assetUrl = new URL("./vancouver-downtown.glb", document.baseURI).href;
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

  let buildings;
  try {
    ({ scene: buildings } = await new GLTFLoader().loadAsync(assetUrl));
  } catch (error) {
    renderer.dispose();
    controls.dispose();
    ui.status.textContent = "Could not load the downtown Vancouver sample.";
    console.error(error);
    return;
  }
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
  ui.heightSummary.textContent =
    `500 × 500 m · 2015 footprints · ${coverage.lidarDerived} LiDAR-derived heights · ${coverage.placeholders} ${coverage.placeholders === 1 ? "placeholder" : "placeholders"}`;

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
  renderer.render(scene, camera);

  const firstSceneMs = performance.now();
  ui.status.hidden = true;
  ui.reset.disabled = false;
  ui.baseline.disabled = false;
  ui.sunTime.disabled = false;
  ui.showShadows.disabled = false;
  ui.reset.addEventListener("click", () => {
    controls.reset();
    ui.sunTime.value = ui.sunTime.defaultValue;
    ui.showShadows.checked = ui.showShadows.defaultChecked;
    updateSunlight();
  });

  let report: object | undefined;
  let run: {
    startedAt?: number;
    previousAt?: number;
    frameTimes: number[];
    drawCalls: number[];
    triangles: number[];
    width: number;
    height: number;
  } | undefined;

  function endRun() {
    run = undefined;
    controls.enabled = true;
    ui.reset.disabled = false;
    ui.baseline.disabled = false;
    ui.sunTime.disabled = false;
    ui.showShadows.disabled = false;
  }

  function cancelRun(message: string) {
    if (!run) return;
    endRun();
    ui.result.textContent = message;
  }

  document.addEventListener("visibilitychange", () => {
    if (document.hidden) cancelRun("Baseline canceled when the tab was hidden.");
  });

  ui.baseline.addEventListener("click", () => {
    report = undefined;
    ui.download.hidden = true;
    ui.result.hidden = false;
    ui.result.textContent = "Measuring one 12-second orbit…";
    ui.reset.disabled = true;
    ui.baseline.disabled = true;
    ui.sunTime.disabled = true;
    ui.showShadows.disabled = true;
    controls.reset();
    controls.enabled = false;
    run = {
      frameTimes: [],
      drawCalls: [],
      triangles: [],
      width: ui.canvas.width,
      height: ui.canvas.height,
    };
  });
  ui.download.addEventListener("click", () => {
    if (report) downloadResult(report);
  });

  let frameCount = 0;
  let windowStartedAt = performance.now();
  renderer.setAnimationLoop((now: number) => {
    if (run && (run.width !== ui.canvas.width || run.height !== ui.canvas.height)) {
      cancelRun("Baseline canceled because the viewport changed.");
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
        run.drawCalls.push(calls);
        run.triangles.push(triangles);
      }
      run.previousAt = now;
      if (now - run.startedAt >= orbitDurationMs && run.frameTimes.length > 0) {
        const stats = summarizeFrames(run.frameTimes);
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
          ...stats,
          maxDrawCalls: Math.max(...run.drawCalls),
          maxTriangles: Math.max(...run.triangles),
        };
        ui.result.textContent = `Baseline: ${stats.averageFps.toFixed(1)} FPS average, ${stats.p95Ms.toFixed(1)} ms p95 frame time.`;
        ui.download.hidden = false;
        endRun();
      }
    }

    frameCount++;
    if (now - windowStartedAt >= 500) {
      ui.fps.textContent = numberFormat.format(Math.round(1000 * frameCount / (now - windowStartedAt)));
      ui.drawCalls.textContent = numberFormat.format(calls);
      ui.triangles.textContent = numberFormat.format(triangles);
      windowStartedAt = now;
      frameCount = 0;
    }
  });
}
