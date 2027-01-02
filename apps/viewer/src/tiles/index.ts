export interface TileSpec {
  id: string;
  file: string;
  min: [number, number, number];
  max: [number, number, number];
  geometryBytes: number;
  offset?: [number, number, number];
}

export interface TileManifest {
  coverage: { lidarDerived: number; placeholders: number };
  tiles: TileSpec[];
}

interface LoadedTile {
  show(visible: boolean): void;
  dispose(): void;
}

export const tileBudgetBytes = 1.5 * 1024 * 1024;
const maxConcurrentLoads = 2;
const maxCachedTiles = 1;

export function createTileStreamer(
  load: (tile: TileSpec, signal: AbortSignal) => Promise<LoadedTile>,
  budgetBytes = tileBudgetBytes,
) {
  const resident = new Map<TileSpec, LoadedTile>();
  const pending = new Map<TileSpec, AbortController>();
  const failures = new Map<TileSpec, { attempts: number; retryAt: number }>();
  let visible = new Set<TileSpec>();
  const bytes = (tile: TileSpec) => 2 * tile.geometryBytes; // CPU and GPU geometry copies.

  function evict(tile: TileSpec) {
    resident.get(tile)?.dispose();
    resident.delete(tile);
  }

  function start(tile: TileSpec) {
    const controller = new AbortController();
    pending.set(tile, controller);
    void load(tile, controller.signal)
      .then((asset) => {
        if (controller.signal.aborted || !visible.has(tile)) {
          asset.dispose();
          return;
        }
        failures.delete(tile);
        asset.show(true);
        resident.set(tile, asset);
      })
      .catch(() => {
        if (controller.signal.aborted) return;
        const attempts = (failures.get(tile)?.attempts ?? 0) + 1;
        failures.set(tile, { attempts, retryAt: performance.now() + 2000 });
      })
      .finally(() => pending.delete(tile));
  }

  return {
    update(priority: readonly TileSpec[]) {
      let room = budgetBytes;
      visible = new Set(priority.filter((tile) => {
        if (bytes(tile) > room) return false;
        room -= bytes(tile);
        return true;
      }));

      const cached: TileSpec[] = [];
      for (const [tile, asset] of resident) {
        asset.show(visible.has(tile));
        if (!visible.has(tile)) cached.push(tile);
      }
      while (cached.length > maxCachedTiles) {
        const oldest = cached.shift();
        if (oldest) evict(oldest);
      }
      for (const tile of cached) {
        if (bytes(tile) > room) evict(tile);
        else room -= bytes(tile);
      }

      for (const [tile, controller] of pending) {
        if (!visible.has(tile)) controller.abort();
      }
      for (const tile of failures.keys()) {
        if (!visible.has(tile)) failures.delete(tile);
      }

      let allocated = [...resident.keys(), ...pending.keys()].reduce((sum, tile) => sum + bytes(tile), 0);
      for (const tile of visible) {
        if (pending.size >= maxConcurrentLoads) break;
        if (resident.has(tile) || pending.has(tile)) continue;
        const failure = failures.get(tile);
        if (failure && (failure.attempts >= 2 || failure.retryAt > performance.now())) continue;
        if (allocated + bytes(tile) > budgetBytes) continue;
        start(tile);
        allocated += bytes(tile);
      }
    },

    get stats() {
      return {
        visible: [...visible].filter((tile) => resident.has(tile)).length,
        needed: visible.size,
        resident: resident.size,
        loading: pending.size,
        failed: failures.size,
        geometryBytes: [...resident.keys()].reduce((sum, tile) => sum + bytes(tile), 0),
      };
    },

    dispose() {
      visible.clear();
      for (const controller of pending.values()) controller.abort();
      for (const tile of resident.keys()) evict(tile);
      failures.clear();
    },
  };
}
