import { createTileStreamer, tileBudgetBytes } from "../tiles";
import type { TileManifest, TileSpec } from "../tiles";

interface TileNode {
  isMesh?: boolean;
  castShadow: boolean;
  receiveShadow: boolean;
  geometry: { dispose(): void };
  material: { dispose(): void };
}

interface TileScene {
  visible: boolean;
  position: { set(x: number, y: number, z: number): void };
  traverse(visitor: (node: TileNode) => void): void;
}

// The Three.js constructors and loader come from the viewer's dynamic CDN imports.
export function createStreamingView(
  loadModel: (data: ArrayBuffer) => Promise<{ scene: TileScene }>,
  root: { add(scene: TileScene): void; remove(scene: TileScene): void },
  manifest: TileManifest,
  baseUrl: URL,
  budgetBytes = tileBudgetBytes,
) {
  const streamer = createTileStreamer(async (tile: TileSpec, signal) => {
    const response = await fetch(new URL(tile.file, baseUrl), { signal });
    if (!response.ok) throw new Error(`Could not load ${tile.id}`);
    const data = await response.arrayBuffer();
    signal.throwIfAborted();
    const { scene } = await loadModel(data);
    if (tile.offset) scene.position.set(...tile.offset);
    scene.visible = false;

    const geometries = new Set<TileNode["geometry"]>();
    const materials = new Set<TileNode["material"]>();
    scene.traverse((node) => {
      if (!node.isMesh) return;
      node.castShadow = true;
      node.receiveShadow = true;
      geometries.add(node.geometry);
      materials.add(node.material);
    });
    root.add(scene);

    return {
      show(visible: boolean) { scene.visible = visible; },
      dispose() {
        root.remove(scene);
        for (const geometry of geometries) geometry.dispose();
        for (const material of materials) material.dispose();
      },
    };
  }, budgetBytes);

  return {
    tiles: manifest.tiles,
    budgetKiB: Math.round(budgetBytes / 1024),
    streamer,
  };
}
