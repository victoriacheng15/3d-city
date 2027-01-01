// Snyder, USGS Professional Paper 1395, equations 8-9 and 8-10.
// The GeoJSON WGS84 coordinates are treated as NAD83 for this preview.
// A realization-specific datum transformation is needed for survey accuracy.
pub(super) fn utm10([longitude, latitude]: [f64; 2]) -> [f64; 2] {
    const SEMI_MAJOR: f64 = 6_378_137.0;
    const FLATTENING: f64 = 1.0 / 298.257_222_101; // GRS 80
    const SCALE: f64 = 0.9996;
    let e2 = FLATTENING * (2.0 - FLATTENING);
    let e4 = e2 * e2;
    let e6 = e4 * e2;
    let latitude = latitude.to_radians();
    let (sin, cos) = latitude.sin_cos();
    let tangent_squared = latitude.tan().powi(2);
    let eccentricity_prime_squared = e2 / (1.0 - e2);
    let c = eccentricity_prime_squared * cos * cos;
    let a = (longitude + 123.0).to_radians() * cos;
    let radius = SEMI_MAJOR / (1.0 - e2 * sin * sin).sqrt();
    let meridian = SEMI_MAJOR
        * ((1.0 - e2 / 4.0 - 3.0 * e4 / 64.0 - 5.0 * e6 / 256.0) * latitude
            - (3.0 * e2 / 8.0 + 3.0 * e4 / 32.0 + 45.0 * e6 / 1024.0) * (2.0 * latitude).sin()
            + (15.0 * e4 / 256.0 + 45.0 * e6 / 1024.0) * (4.0 * latitude).sin()
            - 35.0 * e6 / 3072.0 * (6.0 * latitude).sin());
    [
        500_000.0
            + SCALE
                * radius
                * (a + (1.0 - tangent_squared + c) * a.powi(3) / 6.0
                    + (5.0 - 18.0 * tangent_squared + tangent_squared.powi(2) + 72.0 * c
                        - 58.0 * eccentricity_prime_squared)
                        * a.powi(5)
                        / 120.0),
        SCALE
            * (meridian
                + radius
                    * latitude.tan()
                    * (a.powi(2) / 2.0
                        + (5.0 - tangent_squared + 9.0 * c + 4.0 * c * c) * a.powi(4) / 24.0
                        + (61.0 - 58.0 * tangent_squared + tangent_squared.powi(2) + 600.0 * c
                            - 330.0 * eccentricity_prime_squared)
                            * a.powi(6)
                            / 720.0)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_utm_control_points() {
        assert_eq!(utm10([-123., 0.]), [500_000., 0.]);
        // Snyder table 11, central meridian at latitude 40 degrees.
        let [east, north] = utm10([-123., 40.]);
        assert_eq!(east, 500_000.);
        assert!((north - 4_427_757.0).abs() < 1.0, "{north}");
    }

    #[test]
    fn round_trips_near_the_vancouver_sample() {
        let control = [-123.12096, 49.28384];
        let target = utm10(control);
        let mut estimate = [-123.1207, 49.2847];
        let step = 0.00001;
        // Numerically invert the local projection with a finite-difference Jacobian.
        for _ in 0..4 {
            let [lon, lat] = estimate;
            let [x, y] = utm10(estimate);
            let [ex, ey] = utm10([lon + step, lat]);
            let [nx, ny] = utm10([lon, lat + step]);
            let [a, b, c, d] = [ex - x, nx - x, ey - y, ny - y];
            let determinant = a * d - b * c;
            let [dx, dy] = [target[0] - x, target[1] - y];
            estimate[0] += step * (d * dx - b * dy) / determinant;
            estimate[1] += step * (a * dy - c * dx) / determinant;
        }
        assert!((estimate[0] - control[0]).abs() < 1e-8);
        assert!((estimate[1] - control[1]).abs() < 1e-8);
    }
}
