interface FootprintSample {
  features: {
    id: string;
    properties: { height_metres: number };
    geometry: { coordinates: [number, number][][] };
  }[];
}

export async function mountUi(): Promise<void> {
  const preview = document.querySelector("#footprint-preview");
  const details = document.querySelector("#footprint-details");
  if (!preview || !details) return;

  try {
    const response = await fetch("./synthetic-footprint.geojson");
    if (!response.ok) throw new Error("Sample request failed");
    const sample: FootprintSample = await response.json();
    const [building] = sample.features;
    const [ring] = building.geometry.coordinates;
    const [originLon, originLat] = ring[0];
    const longitudeScale = Math.cos(originLat * Math.PI / 180);
    const points = ring.map(([lon, lat]) => [
      (lon - originLon) * longitudeScale,
      originLat - lat,
    ]);
    const minX = Math.min(...points.map(([x]) => x));
    const minY = Math.min(...points.map(([, y]) => y));
    const width = Math.max(...points.map(([x]) => x)) - minX;
    const height = Math.max(...points.map(([, y]) => y)) - minY;
    const scale = Math.min(200 / width, 140 / height);
    const polygon = document.createElementNS("http://www.w3.org/2000/svg", "polygon");
    polygon.setAttribute("points", points.map(([x, y]) =>
      `${120 + (x - minX - width / 2) * scale},${90 + (y - minY - height / 2) * scale}`,
    ).join(" "));
    polygon.setAttribute("fill", "#c6e0ec");
    polygon.setAttribute("stroke", "#225a77");
    polygon.setAttribute("stroke-width", "2");
    preview.replaceChildren(polygon);
    details.textContent = `${building.id} · Fixture height: ${building.properties.height_metres} m`;
  } catch {
    details.textContent = "Could not load the sample footprint.";
  }
}
