type Point = [f64; 2];
type Edge = [Point; 2];

/// Tessellate a polygon and its holes in horizontal strips, clipping the
/// strips to the square. Edges must be simple and rings must not intersect.
pub fn clip_and_extrude(
    rings: &[Vec<Point>],
    extent: f64,
    ground: f32,
    height: f32,
) -> Option<Vec<[f32; 3]>> {
    let top = ground + height;
    if !extent.is_finite()
        || extent <= 0.0
        || !ground.is_finite()
        || !top.is_finite()
        || top <= ground
        || rings.is_empty()
        || rings.iter().any(|ring| ring.len() < 3)
        || rings
            .iter()
            .flatten()
            .flatten()
            .any(|value| !value.is_finite())
    {
        return None;
    }
    let mut edges = Vec::new();
    for (index, ring) in rings.iter().enumerate() {
        let mut ring = ring.clone();
        let area: f64 = edges_of(&ring)
            .map(|[[ax, az], [bx, bz]]| ax * bz - bx * az)
            .sum();
        if area == 0.0 {
            return None;
        }
        if (area > 0.0) != (index == 0) {
            ring.reverse();
        }
        edges.extend(edges_of(&ring).filter(|[a, b]| a != b));
    }

    let mut levels = vec![-extent, extent];
    for [a, b] in &edges {
        levels.push(a[1].clamp(-extent, extent));
        for x in [-extent, extent] {
            if x > a[0].min(b[0]) && x < a[0].max(b[0]) {
                let t = (x - a[0]) / (b[0] - a[0]);
                levels.push((a[1] + t * (b[1] - a[1])).clamp(-extent, extent));
            }
        }
    }
    levels.sort_by(f64::total_cmp);
    levels.dedup_by(|a, b| (*a - *b).abs() < 1e-8);
    let mut mesh = Vec::new();
    for pair in levels.windows(2) {
        let (z0, z1) = (pair[0], pair[1]);
        let mid = (z0 + z1) / 2.0;
        let mut crossings: Vec<_> = edges
            .iter()
            .filter(|[a, b]| mid > a[1].min(b[1]) && mid < a[1].max(b[1]))
            .collect();
        crossings.sort_by(|a, b| at_z(a, mid).total_cmp(&at_z(b, mid)));
        if crossings.len() % 2 != 0 {
            return None;
        }
        for span in crossings.chunks_exact(2) {
            let (left, right) = (span[0], span[1]);
            if at_z(left, mid) >= extent || at_z(right, mid) <= -extent {
                continue;
            }
            let a = point(left, z0, extent);
            let b = point(right, z0, extent);
            let c = point(right, z1, extent);
            let d = point(left, z1, extent);
            if a[0] < b[0] {
                mesh.extend([vertex(a, top), vertex(c, top), vertex(b, top)]);
            }
            if d[0] < c[0] {
                mesh.extend([vertex(a, top), vertex(d, top), vertex(c, top)]);
            }
            for [start, end] in [[a, b], [b, c], [c, d], [d, a]] {
                if on_boundary(start, end, extent) {
                    wall(&mut mesh, start, end, ground, top);
                }
            }
        }
    }
    if mesh.is_empty() {
        return None;
    }
    for edge in edges {
        if let Some([a, b]) = clip_edge(edge, extent) {
            if !on_boundary(a, b, extent) {
                wall(&mut mesh, a, b, ground, top);
            }
        }
    }
    // Vertices that differ in projected f64 coordinates can coincide after
    // rounding to the f32 positions stored in the GLB.
    let mut write = 0;
    for read in (0..mesh.len()).step_by(3) {
        let [a, b, c] = [mesh[read], mesh[read + 1], mesh[read + 2]];
        let delta = |p: [f32; 3]| [0, 1, 2].map(|axis| f64::from(p[axis]) - f64::from(a[axis]));
        let [ax, ay, az] = delta(b);
        let [bx, by, bz] = delta(c);
        if [ay * bz - az * by, az * bx - ax * bz, ax * by - ay * bx] != [0.0; 3] {
            mesh[write..write + 3].copy_from_slice(&[a, b, c]);
            write += 3;
        }
    }
    mesh.truncate(write);
    (!mesh.is_empty()).then_some(mesh)
}

fn edges_of(ring: &[Point]) -> impl Iterator<Item = Edge> + '_ {
    ring.iter()
        .copied()
        .zip(ring.iter().copied().cycle().skip(1))
        .map(|(a, b)| [a, b])
}

fn at_z([a, b]: &Edge, z: f64) -> f64 {
    a[0] + (z - a[1]) * (b[0] - a[0]) / (b[1] - a[1])
}

fn point(edge: &Edge, z: f64, extent: f64) -> Point {
    [at_z(edge, z).clamp(-extent, extent), z]
}

fn on_boundary(a: Point, b: Point, extent: f64) -> bool {
    (0..2).any(|axis| a[axis].abs() == extent && a[axis] == b[axis])
}

fn clip_edge([a, b]: Edge, extent: f64) -> Option<Edge> {
    let mut enter: f64 = 0.0;
    let mut leave: f64 = 1.0;
    for axis in 0..2 {
        let delta = b[axis] - a[axis];
        if delta == 0.0 {
            if a[axis].abs() > extent {
                return None;
            }
            continue;
        }
        let low = (-extent - a[axis]) / delta;
        let high = (extent - a[axis]) / delta;
        enter = enter.max(low.min(high));
        leave = leave.min(low.max(high));
    }
    (enter < leave).then(|| {
        [enter, leave]
            .map(|t| [0, 1].map(|axis| (a[axis] + t * (b[axis] - a[axis])).clamp(-extent, extent)))
    })
}

fn vertex([x, z]: Point, y: f32) -> [f32; 3] {
    [x as f32, y, z as f32]
}

fn wall(mesh: &mut Vec<[f32; 3]>, a: Point, b: Point, ground: f32, top: f32) {
    if vertex(a, top) != vertex(b, top) {
        mesh.extend([
            vertex(a, ground),
            vertex(a, top),
            vertex(b, ground),
            vertex(b, ground),
            vertex(a, top),
            vertex(b, top),
        ]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drops_roof_triangles_that_collapse_at_f32_precision() {
        let outline = vec![
            [100., 100.],
            [110., 100.],
            [110., 110.],
            [105., 110.000_000_01],
            [100., 110.],
        ];
        let mesh = clip_and_extrude(&[outline], 250., 0., 10.).unwrap();
        let roof = mesh
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|triangle| triangle.iter().all(|point| point[1] == 10.));
        let areas: Vec<_> = roof
            .map(|[a, b, c]| {
                ((b[0] - a[0]) * (c[2] - a[2]) - (b[2] - a[2]) * (c[0] - a[0])).abs() / 2.
            })
            .collect();
        assert!(areas.iter().all(|area| *area > 0.));
        assert_eq!(areas.iter().sum::<f32>(), 100.);
    }

    #[test]
    fn clips_concave_polygon_and_preserves_courtyard() {
        let exterior = vec![
            [-4., -4.],
            [4., -4.],
            [4., 4.],
            [2., 4.],
            [2., 0.],
            [1., 0.],
            [1., 4.],
            [-4., 4.],
        ];
        let hole = vec![[-2., -2.], [-1., -2.], [-1., -1.], [-2., -1.]];
        let mesh = clip_and_extrude(&[exterior, hole], 3., 0., 10.).unwrap();
        assert!(mesh.iter().all(|p| p[0].abs() <= 3. && p[2].abs() <= 3.));
        let roof_area: f32 = mesh
            .chunks_exact(3)
            .filter(|t| t.iter().all(|p| p[1] == 10.))
            .map(|t| {
                let [a, b, c] = [t[0], t[1], t[2]];
                ((b[0] - a[0]) * (c[2] - a[2]) - (b[2] - a[2]) * (c[0] - a[0])).abs() / 2.
            })
            .sum();
        assert!((roof_area - 32.).abs() < 1e-5, "{roof_area}");
    }
}
