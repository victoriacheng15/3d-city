mod clip;
pub use clip::clip_and_extrude;

/// A footprint in local east/south metres with a triangulated roof.
/// Rings are open and oriented clockwise for the exterior, counterclockwise
/// for holes, as viewed on a map with south pointing down.
pub fn extrude(
    rings: &[Vec<[f32; 2]>],
    roof: &[[[f32; 2]; 3]],
    ground: f32,
    height: f32,
) -> Option<Vec<[f32; 3]>> {
    let top = ground + height;
    if !ground.is_finite()
        || !top.is_finite()
        || top <= ground
        || rings.is_empty()
        || roof.is_empty()
        || rings.iter().any(|ring| ring.len() < 3)
        || rings
            .iter()
            .flatten()
            .chain(roof.iter().flatten())
            .flatten()
            .any(|value| !value.is_finite())
    {
        return None;
    }
    let mut positions = Vec::new();
    for triangle in roof {
        let [[ax, az], [bx, bz], [cx, cz]] = *triangle;
        let area = (bx - ax) * (cz - az) - (bz - az) * (cx - ax);
        if !area.is_finite() || area == 0.0 {
            return None;
        }
        let a = [ax, top, az];
        let b = [bx, top, bz];
        let c = [cx, top, cz];
        positions.extend(if area < 0.0 { [a, b, c] } else { [a, c, b] });
    }
    for ring in rings {
        for (&[ax, az], &[bx, bz]) in ring.iter().zip(ring.iter().cycle().skip(1)) {
            if [ax, az] == [bx, bz] {
                return None;
            }
            let a = [ax, ground, az];
            let b = [bx, ground, bz];
            let c = [bx, top, bz];
            let d = [ax, top, az];
            positions.extend([a, d, b, b, d, c]);
        }
    }
    Some(positions)
}
