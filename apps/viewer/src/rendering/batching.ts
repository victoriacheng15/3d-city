interface Geometry {
  clone(): Geometry;
  applyMatrix4(matrix: object): Geometry;
  dispose(): void;
}

interface BuildingNode {
  isMesh?: boolean;
  geometry: Geometry;
  material: object;
  matrixWorld: object;
}

interface BuildingScene {
  updateMatrixWorld(force: boolean): void;
  traverse(visitor: (node: BuildingNode) => void): void;
}

export function mergeBuildings(
  buildings: BuildingScene,
  deinterleaveGeometry: (geometry: Geometry) => void,
  mergeGeometries: (geometries: Geometry[]) => Geometry | null,
) {
  const byMaterial = new Map<object, Geometry[]>();
  buildings.updateMatrixWorld(true);
  buildings.traverse((node) => {
    if (!node.isMesh) return;
    if (Array.isArray(node.material)) {
      throw new Error("The sample requires one material per building mesh.");
    }
    const geometry = node.geometry.clone().applyMatrix4(node.matrixWorld);
    // The GLB packs position, normal and color in the same vertex buffer.
    deinterleaveGeometry(geometry);
    const group = byMaterial.get(node.material);
    if (group) group.push(geometry);
    else byMaterial.set(node.material, [geometry]);
  });

  return [...byMaterial].map(([material, geometries]) => {
    const geometry = mergeGeometries(geometries);
    for (const source of geometries) source.dispose();
    if (!geometry) throw new Error("Building geometry attributes are incompatible.");
    return { geometry, material };
  });
}
