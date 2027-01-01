// Approximate solar position for the downtown sample on June 21.
// NOAA General Solar Position Calculations:
// https://gml.noaa.gov/grad/solcalc/solareqns.PDF
export const sunlightDate = "2026-06-21";
const longitude = -123.1207;
const degrees = Math.PI / 180;
const latitude = 49.2847 * degrees;
const utcOffsetHours = -7; // Vancouver Pacific Time (PCT).
const dayOfYear = 172;
const gridConvergence = Math.atan(
  Math.tan((longitude + 123) * degrees) * Math.sin(latitude),
);

export function sunPosition(localMinutes: number) {
  const utcHours = (localMinutes / 60 - utcOffsetHours) % 24;
  const utcDay = dayOfYear + Math.floor((localMinutes / 60 - utcOffsetHours) / 24);
  const yearAngle = (2 * Math.PI / 365) * (utcDay - 1 + (utcHours - 12) / 24);
  const equationOfTime = 229.18 * (
    .000075 + .001868 * Math.cos(yearAngle) - .032077 * Math.sin(yearAngle)
    - .014615 * Math.cos(2 * yearAngle) - .040849 * Math.sin(2 * yearAngle)
  );
  const declination = .006918 - .399912 * Math.cos(yearAngle) + .070257 * Math.sin(yearAngle)
    - .006758 * Math.cos(2 * yearAngle) + .000907 * Math.sin(2 * yearAngle)
    - .002697 * Math.cos(3 * yearAngle) + .00148 * Math.sin(3 * yearAngle);
  const solarMinutes = localMinutes + equationOfTime + 4 * longitude - 60 * utcOffsetHours;
  const hourAngle = (solarMinutes / 4 - 180) * degrees;
  const east = -Math.cos(declination) * Math.sin(hourAngle);
  const north = Math.cos(latitude) * Math.sin(declination)
    - Math.sin(latitude) * Math.cos(declination) * Math.cos(hourAngle);
  const up = Math.sin(latitude) * Math.sin(declination)
    + Math.cos(latitude) * Math.cos(declination) * Math.cos(hourAngle);
  // Rotate true east/north into UTM grid east/north. Scene Z is grid south.
  const direction: [number, number, number] = [
    east * Math.cos(gridConvergence) - north * Math.sin(gridConvergence),
    up,
    -(north * Math.cos(gridConvergence) + east * Math.sin(gridConvergence)),
  ];
  return {
    direction,
    elevationDegrees: Math.asin(up) / degrees,
    azimuthDegrees: (Math.atan2(east, north) / degrees + 360) % 360,
  };
}
