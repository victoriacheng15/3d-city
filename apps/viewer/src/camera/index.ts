const initialAngle = Math.PI / 4;

export const orbitDurationMs = 12_000;

export function orbitPosition(progress: number): [number, number, number] {
  const angle = initialAngle + progress * 2 * Math.PI;
  return [650 * Math.cos(angle), 430, 650 * Math.sin(angle)];
}
