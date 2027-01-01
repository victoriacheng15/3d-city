use std::fs;

use serde::Deserialize;
use serde_json::Value;

use crate::lidar::Lidar;
use crate::projection::utm10;
use crate::{glb, BuildingHeight, BuildingMetadata, ProcessError, ProcessOutput, ProcessRequest};

#[derive(Deserialize)]
struct Sample {
    sample_crs: String,
    center_wgs84_lon_lat: [f64; 2],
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
    let [longitude, latitude] = sample.center_wgs84_lon_lat;
    if sample.sample_crs != "EPSG:26910"
        || !(-126.0..=-120.0).contains(&longitude)
        || !(0.0..=84.0).contains(&latitude)
        || !valid_height(sample.half_extent_metres)
        || request
            .estimated_height_metres
            .is_some_and(|height| !valid_height(height))
    {
        return Err(ProcessError::InvalidInput(
            "Invalid zone 10 sample or estimated height".into(),
        ));
    }
    let data = fs::read(request.footprints)?;
    let collection: FeatureCollection = serde_json::from_slice(&data)
        .map_err(|error| ProcessError::InvalidInput(format!("Invalid GeoJSON: {error}")))?;
    if collection.kind != "FeatureCollection" {
        return Err(ProcessError::InvalidInput(
            "Expected a GeoJSON FeatureCollection".into(),
        ));
    }

    let origin = utm10(sample.center_wgs84_lon_lat);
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
                city_geometry::clip_and_extrude(rings, extent, 0.0, height_metres as f32)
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
