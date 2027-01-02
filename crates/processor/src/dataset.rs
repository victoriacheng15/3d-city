use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::Deserialize;
use serde_json::{json, Value};

use crate::lidar::Lidar;
use crate::projection::utm10;
use crate::{glb, BuildingHeight, BuildingMetadata, ProcessError, ProcessOutput, ProcessRequest};

#[derive(Deserialize)]
struct Sample {
    sample_crs: String,
    center_wgs84_lon_lat: Option<[f64; 2]>,
    center_utm_metres: Option<[f64; 2]>,
    half_extent_metres: f64,
}

#[derive(Deserialize)]
struct FeatureCollection {
    #[serde(rename = "type")]
    kind: String,
    features: Vec<Feature>,
}

#[derive(Deserialize)]
struct Feature {
    id: Option<Value>,
    properties: Option<Properties>,
    geometry: Option<Geometry>,
}

#[derive(Default, Deserialize)]
struct Properties {
    global_id: Option<String>,
    height_metres: Option<f64>,
}

type Polygon = Vec<Vec<Vec<f64>>>;

#[derive(Deserialize)]
#[serde(tag = "type", content = "coordinates")]
enum Geometry {
    Polygon(Polygon),
    MultiPolygon(Vec<Polygon>),
    #[serde(other)]
    Unsupported,
}

pub fn process_dataset(request: &ProcessRequest<'_>) -> Result<ProcessOutput, ProcessError> {
    let sample: Sample = toml::from_str(&fs::read_to_string(request.sample_metadata)?)
        .map_err(|error| ProcessError::InvalidInput(format!("Invalid sample metadata: {error}")))?;
    let origin = match (sample.center_wgs84_lon_lat, sample.center_utm_metres) {
        (Some([lon, lat]), None)
            if (-126.0..=-120.0).contains(&lon) && (0.0..=84.0).contains(&lat) =>
        {
            utm10([lon, lat])
        }
        (None, Some([east, north]))
            if (100_000.0..=900_000.0).contains(&east) && (0.0..=10_000_000.0).contains(&north) =>
        {
            [east, north]
        }
        _ => {
            return Err(ProcessError::InvalidInput(
                "Invalid zone 10 sample center".into(),
            ))
        }
    };
    if sample.sample_crs != "EPSG:26910"
        || !valid_height(sample.half_extent_metres)
        || request
            .estimated_height_metres
            .is_some_and(|height| !valid_height(height))
    {
        return Err(ProcessError::InvalidInput(
            "Invalid zone 10 sample or estimated height".into(),
        ));
    }
    let collection = read_footprints(request.footprints)?;

    let whole_buildings = sample.center_utm_metres.is_some();
    let extent = sample.half_extent_metres;
    let lidar = Lidar::read(request.lidar_tiles, origin, extent)?;
    let mut buildings = Vec::new();
    let mut meshes = Vec::new();
    let mut skipped = Vec::new();
    for (index, feature) in collection.features.into_iter().enumerate() {
        let properties = feature.properties.unwrap_or_default();
        let id = properties
            .global_id
            .or_else(|| feature.id.as_ref().and_then(feature_id))
            .unwrap_or_else(|| format!("feature-{}", index + 1));
        let polygons = match feature.geometry {
            Some(Geometry::Polygon(polygon)) => vec![polygon],
            Some(Geometry::MultiPolygon(polygons)) => polygons,
            _ => {
                skipped.push(format!("{id}: unsupported or missing geometry"));
                continue;
            }
        };
        let mut projected_polygons = Vec::new();
        let mut visible_polygons = Vec::new();
        for polygon in polygons {
            let Some(rings) = project_polygon(&polygon, origin) else {
                skipped.push(format!("{id}: invalid polygon coordinates"));
                continue;
            };
            let Some(exterior) = rings.first() else {
                skipped.push(format!("{id}: empty polygon"));
                continue;
            };
            if !(0..2).any(|axis| {
                exterior.iter().all(|point| point[axis] <= -extent)
                    || exterior.iter().all(|point| point[axis] >= extent)
            }) {
                visible_polygons.push(projected_polygons.len());
            }
            projected_polygons.push(rings);
        }
        let mut mesh_extent = extent;
        if whole_buildings && !projected_polygons.is_empty() {
            let (mut min, mut max) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
            for point in projected_polygons.iter().flatten().flatten() {
                for axis in 0..2 {
                    min[axis] = min[axis].min(point[axis]);
                    max[axis] = max[axis].max(point[axis]);
                }
            }
            let center = [0, 1].map(|axis| (min[axis] + max[axis]) / 2.0);
            if center
                .iter()
                .any(|value| !(-extent..extent).contains(value))
            {
                continue;
            }
            visible_polygons = (0..projected_polygons.len()).collect();
            mesh_extent = min
                .into_iter()
                .chain(max)
                .map(f64::abs)
                .fold(extent, f64::max)
                + 1.0;
        }
        if visible_polygons.is_empty() {
            continue;
        }
        let (ground_elevation_metres, height, height_metres) =
            if let Some(value) = properties.height_metres.filter(|h| valid_height(*h)) {
                (None, BuildingHeight::SourceProvided(value), value)
            } else if let Some((ground, value)) = lidar.estimate(&projected_polygons) {
                (Some(ground), BuildingHeight::LidarDerived(value), value)
            } else if let Some(value) = request.estimated_height_metres {
                (None, BuildingHeight::Estimated(value), value)
            } else {
                skipped.push(format!("{id}: missing building height"));
                continue;
            };
        let mut mesh = Vec::new();
        for index in visible_polygons {
            let rings = &projected_polygons[index];
            if let Some(positions) =
                city_geometry::clip_and_extrude(rings, mesh_extent, 0.0, height_metres as f32)
            {
                mesh.extend(positions);
            } else {
                skipped.push(format!("{id}: polygon empty or invalid after clipping"));
            }
        }
        if !mesh.is_empty() {
            buildings.push(BuildingMetadata {
                id,
                ground_elevation_metres,
                height,
            });
            meshes.push(mesh);
        }
    }
    if meshes.is_empty() {
        return Err(ProcessError::InvalidInput(format!(
            "No buildings could be exported ({} skipped). Check extent, geometry, and available heights.",
            skipped.len()
        )));
    }
    let entries: Vec<_> = buildings
        .iter()
        .zip(meshes.iter().map(Vec::as_slice))
        .collect();
    let mut bytes = Vec::new();
    glb::write_glb(&mut bytes, &entries)?;
    fs::write(request.output_glb, bytes)?;
    Ok(ProcessOutput {
        glb: request.output_glb.to_owned(),
        skipped,
        buildings,
    })
}

fn read_footprints(path: &Path) -> Result<FeatureCollection, ProcessError> {
    let collection: FeatureCollection = serde_json::from_slice(&fs::read(path)?)
        .map_err(|error| ProcessError::InvalidInput(format!("Invalid GeoJSON: {error}")))?;
    if collection.kind != "FeatureCollection" {
        return Err(ProcessError::InvalidInput(
            "Expected a GeoJSON FeatureCollection".into(),
        ));
    }
    Ok(collection)
}

/// Export footprint edges in half-metre increments, grouped in 1 km chunks.
pub fn export_footprints(
    footprints: &Path,
    output: &Path,
    origin: [f64; 2],
) -> Result<(), ProcessError> {
    let collection = read_footprints(footprints)?;
    let mut chunks = BTreeMap::<[i32; 2], Vec<[i16; 2]>>::new();
    let mut buildings = 0;
    for feature in collection.features {
        let polygons = match feature.geometry {
            Some(Geometry::Polygon(polygon)) => vec![polygon],
            Some(Geometry::MultiPolygon(polygons)) => polygons,
            _ => continue,
        };
        let mut exported = false;
        for rings in polygons
            .iter()
            .filter_map(|polygon| project_polygon(polygon, origin))
        {
            let Some(anchor) = rings.first().and_then(|ring| ring.first()) else {
                continue;
            };
            let cell = anchor.map(|value| (value / 1000.).floor() as i32);
            for ring in rings {
                let points: Vec<_> = ring
                    .iter()
                    .map(|point| point.map(|value| (value * 2.).round()))
                    .collect();
                if points
                    .iter()
                    .flatten()
                    .any(|&value| value < f64::from(i16::MIN) || value > f64::from(i16::MAX))
                {
                    return Err(ProcessError::InvalidInput(
                        "Footprint outside the flat map coordinate range".into(),
                    ));
                }
                for (&a, &b) in points.iter().zip(points.iter().cycle().skip(1)) {
                    if a != b {
                        chunks
                            .entry(cell)
                            .or_default()
                            .extend([a, b].map(|p| p.map(|n| n as i16)));
                        exported = true;
                    }
                }
            }
        }
        buildings += usize::from(exported);
    }
    fs::create_dir_all(output)?;
    let mut tiles = Vec::new();
    for ([x, z], positions) in chunks {
        let id = format!("{x}_{z}");
        let file = format!("{id}.bin");
        let min = [0, 1].map(|axis| positions.iter().map(|p| p[axis]).min().unwrap());
        let max = [0, 1].map(|axis| positions.iter().map(|p| p[axis]).max().unwrap());
        let bytes: Vec<_> = positions
            .iter()
            .flatten()
            .flat_map(|n| n.to_le_bytes())
            .collect();
        fs::write(output.join(&file), bytes)?;
        tiles.push(json!({
            "id": id, "file": file,
            "min": [f64::from(min[0]) / 2., 0., f64::from(min[1]) / 2.],
            "max": [f64::from(max[0]) / 2., 0., f64::from(max[1]) / 2.],
            "geometryBytes": positions.len() * 12,
        }));
    }
    fs::write(
        output.join("manifest.json"),
        json!({ "buildings": buildings, "tiles": tiles }).to_string(),
    )?;
    println!(
        "Exported {buildings} flat footprints in {} chunks",
        tiles.len()
    );
    Ok(())
}

/// Export local east/south polygon rings for a flat map layer.
pub fn export_areas(input: &Path, output: &Path, origin: [f64; 2]) -> Result<(), ProcessError> {
    let collection = read_footprints(input)?;
    let mut areas = Vec::new();
    for feature in collection.features {
        let polygons = match feature.geometry {
            Some(Geometry::Polygon(polygon)) => vec![polygon],
            Some(Geometry::MultiPolygon(polygons)) => polygons,
            _ => {
                return Err(ProcessError::InvalidInput(
                    "Expected polygon areas in the GeoJSON".into(),
                ))
            }
        };
        for polygon in polygons {
            let mut rings = project_polygon(&polygon, origin)
                .filter(|rings| !rings.is_empty())
                .ok_or_else(|| ProcessError::InvalidInput("Invalid area polygon".into()))?;
            for value in rings.iter_mut().flatten().flatten() {
                *value = (*value * 100.).round() / 100.;
            }
            areas.push(rings);
        }
    }
    fs::write(
        output,
        serde_json::to_vec(&areas).map_err(std::io::Error::other)?,
    )?;
    println!("Exported {} area polygons", areas.len());
    Ok(())
}

fn project_polygon(polygon: &Polygon, origin: [f64; 2]) -> Option<Vec<Vec<[f64; 2]>>> {
    polygon
        .iter()
        .map(|ring| {
            if ring.len() < 4 || ring.first() != ring.last() {
                return None;
            }
            ring[..ring.len() - 1]
                .iter()
                .map(|point| {
                    let [lon, lat, ..] = point.as_slice() else {
                        return None;
                    };
                    if !(-180.0..=180.0).contains(lon) || !(-90.0..=90.0).contains(lat) {
                        return None;
                    }
                    let [east, north] = utm10([*lon, *lat]);
                    Some([east - origin[0], origin[1] - north])
                })
                .collect()
        })
        .collect()
}

fn feature_id(id: &Value) -> Option<String> {
    id.as_str()
        .map(str::to_owned)
        .or_else(|| id.as_number().map(ToString::to_string))
}

fn valid_height(value: f64) -> bool {
    value > 0.0 && (value as f32).is_finite()
}
