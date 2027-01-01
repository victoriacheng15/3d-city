export function summarizeFrames(frameTimes: readonly number[]) {
  const sorted = [...frameTimes].sort((a, b) => a - b);
  const count = sorted.length;
  const averageMs = sorted.reduce((sum, sample) => sum + sample, 0) / count;
  return {
    frameCount: count,
    averageMs,
    averageFps: 1000 / averageMs,
    p95Ms: sorted[Math.ceil(count * .95) - 1],
  };
}

export function downloadResult(result: object) {
  const url = URL.createObjectURL(new Blob(
    [JSON.stringify(result, null, 2)],
    { type: "application/json" },
  ));
  const link = document.createElement("a");
  link.href = url;
  link.download = "vancouver-orbit-comparison.json";
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}
