use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

type Point = [f64; 2];
type Polygon = Vec<Vec<Point>>;
type Bounds = [Point; 2];

const GROUND_MARGIN: f64 = 12.0;
const BUCKET_METRES: f64 = 10.0;
const FOOTPRINT_MARGIN: f64 = 100.0;
const TILE_SEAM_TOLERANCE: f64 = 0.01;

struct Elevation {
    position: Point,
    metres: f64,
    building: bool,
}

pub(crate) struct Lidar {
    coverage: Vec<Bounds>,
    limit: f64,
    buckets: HashMap<[i64; 2], Vec<Elevation>>,
}

impl Lidar {
    /// Read uncompressed LAS 1.4 points in the same projected horizontal CRS as
    /// the sample, retaining only ground and building returns near the sample.
    pub(crate) fn read(paths: &[&Path], origin: Point, extent: f64) -> io::Result<Self> {
        let mut lidar = Self {
            coverage: Vec::new(),
            limit: extent + FOOTPRINT_MARGIN + GROUND_MARGIN,
            buckets: HashMap::new(),
        };
        for path in paths {
            lidar.read_tile(path, origin).map_err(|error| {
                io::Error::new(error.kind(), format!("{}: {error}", path.display()))
            })?;
        }
        Ok(lidar)
    }

    fn read_tile(&mut self, path: &Path, origin: Point) -> io::Result<()> {
        let mut input = BufReader::with_capacity(1024 * 1024, File::open(path)?);
        let mut header = [0; 375];
        input.read_exact(&mut header)?;
        let format = header[104];
        let point_size = u16_at(&header, 105) as usize;
        let point_offset = u64::from(u32_at(&header, 96));
        if &header[..4] != b"LASF"
            || header[24..26] != [1, 4]
            || !matches!(format, 6..=10)
            || !(30..=1024).contains(&point_size)
            || point_offset < 375
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "expected an uncompressed LAS 1.4 file with point format 6–10",
            ));
        }
        let point_count = u64::from_le_bytes(header[247..255].try_into().unwrap());
        let scales = [131, 139, 147].map(|offset| f64_at(&header, offset));
        let offsets = [155, 163, 171].map(|offset| f64_at(&header, offset));
        let bounds = [
            [
                f64_at(&header, 187) - origin[0],
                origin[1] - f64_at(&header, 195),
            ],
            [
                f64_at(&header, 179) - origin[0],
                origin[1] - f64_at(&header, 203),
            ],
        ];
        if scales
            .iter()
            .any(|value| !value.is_finite() || *value <= 0.0)
            || offsets
                .iter()
                .chain(bounds.iter().flatten())
                .any(|value| !value.is_finite())
            || (0..2).any(|axis| bounds[0][axis] > bounds[1][axis])
            || point_count
                .checked_mul(point_size as u64)
                .and_then(|bytes| bytes.checked_add(point_offset))
                .is_none_or(|end| {
                    end > input
                        .get_ref()
                        .metadata()
                        .map_or(0, |metadata| metadata.len())
                })
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid LAS bounds or point records",
            ));
        }
        let limit = self.limit;
        if (0..2).any(|axis| bounds[0][axis] >= limit || bounds[1][axis] <= -limit) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "LAS tile does not overlap the sample",
            ));
        }

        input.seek(SeekFrom::Start(point_offset))?;
        let mut bytes = vec![0; point_size * 4096];
        let mut remaining = point_count;
        while remaining != 0 {
            let count = remaining.min(4096) as usize;
            let chunk = &mut bytes[..count * point_size];
            input.read_exact(chunk)?;
            for record in chunk.chunks_exact(point_size) {
                let class = record[16];
                if !matches!(class, 2 | 6) || record[15] & 4 != 0 {
                    continue;
                }
                let coordinate = |axis| {
                    f64::from(i32::from_le_bytes(
                        record[axis * 4..axis * 4 + 4].try_into().unwrap(),
                    )) * scales[axis]
                        + offsets[axis]
                };
                let position = [coordinate(0) - origin[0], origin[1] - coordinate(1)];
                if position.iter().any(|value| value.abs() > limit) {
                    continue;
                }
                self.buckets
                    .entry(bucket(position))
                    .or_default()
                    .push(Elevation {
                        position,
                        metres: coordinate(2),
                        building: class == 6,
                    });
            }
            remaining -= count as u64;
        }

        self.coverage.push(bounds);
        Ok(())
    }

    pub(crate) fn estimate(&self, polygons: &[Polygon]) -> Option<(f64, f64)> {
        let bounds = polygons
            .iter()
            .filter_map(|polygon| polygon.first())
            .flatten()
            .fold(
                [[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]],
                |bounds, point| {
                    [
                        [bounds[0][0].min(point[0]), bounds[0][1].min(point[1])],
                        [bounds[1][0].max(point[0]), bounds[1][1].max(point[1])],
                    ]
                },
            );
        if (0..2).any(|axis| {
            bounds[0][axis] >= bounds[1][axis]
                || bounds[0][axis] < -self.limit
                || bounds[1][axis] > self.limit
        }) || !covers(bounds, &self.coverage)
        {
            return None;
        }
        let search = [
            bounds[0].map(|n| n - GROUND_MARGIN),
            bounds[1].map(|n| n + GROUND_MARGIN),
        ];
        let [min, max] = search.map(bucket);
        let (mut roof, mut ground) = (Vec::new(), Vec::new());
        let mut interior_ground = 0;
        for x in min[0]..=max[0] {
            for z in min[1]..=max[1] {
                for point in self.buckets.get(&[x, z]).into_iter().flatten() {
                    if !in_bounds(point.position, search) {
                        continue;
                    }
                    let inside = in_bounds(point.position, bounds)
                        && polygons
                            .iter()
                            .any(|polygon| in_polygon(point.position, polygon));
                    match (inside, point.building) {
                        (true, true) => roof.push(point.metres),
                        (true, false) => interior_ground += 1,
                        (false, false) => ground.push(point.metres),
                        _ => {}
                    }
                }
            }
        }
        // Reject footprints where ground dominates the classified returns.
        if roof.len() < 20 || ground.len() < 20 || interior_ground > roof.len() {
            return None;
        }
        let ground = percentile(&mut ground, 50);
        let height = percentile(&mut roof, 90) - ground;
        (height >= 2.0 && height.is_finite()).then_some((ground, height))
    }
}

/// Check the footprint bounds against the union of the supplied tiles.
fn covers([min, max]: Bounds, tiles: &[Bounds]) -> bool {
    let tiles: Vec<_> = tiles
        .iter()
        .map(|[low, high]| {
            [
                low.map(|value| value - TILE_SEAM_TOLERANCE),
                high.map(|value| value + TILE_SEAM_TOLERANCE),
            ]
        })
        .filter(|[low, high]| (0..2).all(|axis| low[axis] < max[axis] && high[axis] > min[axis]))
        .collect();
    let mut x_edges = vec![min[0], max[0]];
    for [low, high] in &tiles {
        x_edges.extend([low[0].max(min[0]), high[0].min(max[0])]);
    }
    x_edges.sort_by(f64::total_cmp);
    x_edges.dedup();
    x_edges.windows(2).all(|edge| {
        let x = (edge[0] + edge[1]) / 2.0;
        let mut spans: Vec<_> = tiles
            .iter()
            .filter(|[low, high]| low[0] <= x && x <= high[0])
            .map(|[low, high]| [low[1], high[1]])
            .collect();
        spans.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let mut covered_to = min[1];
        for [start, end] in spans {
            if start > covered_to {
                break;
            }
            covered_to = covered_to.max(end);
        }
        covered_to >= max[1]
    })
}

fn in_bounds(point: Point, bounds: Bounds) -> bool {
    (0..2).all(|axis| point[axis] >= bounds[0][axis] && point[axis] <= bounds[1][axis])
}

fn in_polygon([x, z]: Point, polygon: &Polygon) -> bool {
    polygon.iter().flatten().count() >= 3
        && polygon.iter().fold(false, |inside, ring| {
            ring.iter()
                .zip(ring.iter().cycle().skip(1))
                .fold(inside, |inside, (a, b)| {
                    inside
                        ^ ((a[1] > z) != (b[1] > z)
                            && x < a[0] + (z - a[1]) * (b[0] - a[0]) / (b[1] - a[1]))
                })
        })
}

fn percentile(values: &mut [f64], percent: usize) -> f64 {
    let index = (values.len() * percent).div_ceil(100) - 1;
    *values.select_nth_unstable_by(index, f64::total_cmp).1
}

fn bucket(point: Point) -> [i64; 2] {
    point.map(|value| (value / BUCKET_METRES).floor() as i64)
}

fn u16_at(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap())
}

fn u32_at(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn f64_at(bytes: &[u8], offset: usize) -> f64 {
    f64::from_le_bytes(bytes[offset..offset + 8].try_into().unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_roof_percentile_and_nearby_ground_only_for_covered_footprints() {
        let mut tile = Lidar {
            coverage: vec![[[0., 0.], [15., 100.]], [[15.001, 0.], [100., 100.]]],
            limit: 125.,
            buckets: HashMap::new(),
        };
        for (position, metres, building) in [
            ([15., 15.], 55., true),
            ([9., 15.], 25., false),
            ([18., 18.], 900., false),
        ] {
            let count = if metres == 900. { 1 } else { 20 };
            for _ in 0..count {
                tile.buckets
                    .entry(bucket(position))
                    .or_default()
                    .push(Elevation {
                        position,
                        metres,
                        building,
                    });
            }
        }
        let footprint = [vec![vec![[10., 10.], [20., 10.], [20., 20.], [10., 20.]]]];
        assert_eq!(tile.estimate(&footprint), Some((25., 30.)));
        tile.coverage.pop();
        assert_eq!(tile.estimate(&footprint), None);
    }
}
