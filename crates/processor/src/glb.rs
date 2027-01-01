use std::io::{self, Write};

use serde_json::json;

use crate::{BuildingHeight, BuildingMetadata};

const VERTEX_BYTES: u32 = 36;

pub(super) fn write_glb(
    mut output: impl Write,
    buildings: &[(&BuildingMetadata, &[[f32; 3]])],
) -> io::Result<()> {
    let mut nodes = Vec::new();
    let mut meshes = Vec::new();
    let mut accessors = Vec::new();
    let mut buffer_views = Vec::new();
    let mut binary_length = 0_u32;
    for (index, (building, positions)) in buildings.iter().enumerate() {
        if positions.is_empty()
            || positions.len() % 3 != 0
            || positions.iter().flatten().any(|value| !value.is_finite())
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid triangle positions",
            ));
        }
        let mut min = positions[0];
        let mut max = positions[0];
        for point in *positions {
            for axis in 0..3 {
                min[axis] = min[axis].min(point[axis]);
                max[axis] = max[axis].max(point[axis]);
            }
        }
        let length = u32::try_from(positions.len())
            .ok()
            .and_then(|length| length.checked_mul(VERTEX_BYTES))
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidInput, "GLB buffer is too large")
            })?;
        let (height_source, height_metres) = match building.height {
            BuildingHeight::SourceProvided(value) => ("source_provided", Some(value)),
            BuildingHeight::LidarDerived(value) => ("lidar_derived", Some(value)),
            BuildingHeight::Estimated(value) => ("estimated", Some(value)),
            BuildingHeight::Missing => ("missing", None),
        };
        nodes.push(json!({ "mesh": index, "extras": {
            "buildingId": building.id,
            "heightSource": height_source,
            "heightMetres": height_metres,
            "groundElevationMetres": building.ground_elevation_metres
        }}));
        let position = accessors.len();
        meshes.push(json!({ "primitives": [{
            "attributes": { "POSITION": position, "NORMAL": position + 1, "COLOR_0": position + 2 },
            "material": 0
        }] }));
        accessors.push(json!({
            "bufferView": index, "componentType": 5126, "count": positions.len(),
            "type": "VEC3", "min": min, "max": max
        }));
        for byte_offset in [12, 24] {
            accessors.push(json!({
                "bufferView": index, "byteOffset": byte_offset, "componentType": 5126,
                "count": positions.len(), "type": "VEC3"
            }));
        }
        buffer_views.push(json!({
            "buffer": 0, "byteOffset": binary_length, "byteLength": length,
            "byteStride": VERTEX_BYTES, "target": 34962
        }));
        binary_length = binary_length.checked_add(length).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "GLB buffer is too large")
        })?;
    }
    let mut json = serde_json::to_vec(&json!({
        "asset": { "version": "2.0" },
        "scene": 0,
        "scenes": [{ "nodes": (0..nodes.len()).collect::<Vec<_>>() }],
        "nodes": nodes,
        "meshes": meshes,
        "materials": [{ "pbrMetallicRoughness": { "metallicFactor": 0, "roughnessFactor": 1 } }],
        "accessors": accessors,
        "bufferViews": buffer_views,
        "buffers": [{ "byteLength": binary_length }]
    }))?;
    json.resize(json.len().next_multiple_of(4), b' ');
    let json_length = u32::try_from(json.len())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "GLB metadata is too large"))?;
    let total_length = json_length
        .checked_add(binary_length)
        .and_then(|n| n.checked_add(28))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "GLB file is too large"))?;
    output.write_all(b"glTF")?;
    output.write_all(&2_u32.to_le_bytes())?;
    output.write_all(&total_length.to_le_bytes())?;
    output.write_all(&json_length.to_le_bytes())?;
    output.write_all(b"JSON")?;
    output.write_all(&json)?;
    output.write_all(&binary_length.to_le_bytes())?;
    output.write_all(b"BIN\0")?;
    for (_, positions) in buildings {
        for triangle in positions.chunks_exact(3) {
            let normal = triangle_normal(triangle)?;
            let color: [f32; 3] = if normal[1] > 0.5 {
                [0.56, 0.61, 0.63]
            } else {
                [0.22, 0.34, 0.42]
            };
            for vertex in triangle {
                for value in vertex.iter().chain(&normal).chain(&color) {
                    output.write_all(&value.to_le_bytes())?;
                }
            }
        }
    }
    Ok(())
}

fn triangle_normal(triangle: &[[f32; 3]]) -> io::Result<[f32; 3]> {
    let edge = |end: usize| {
        [0, 1, 2].map(|axis| f64::from(triangle[end][axis]) - f64::from(triangle[0][axis]))
    };
    let [ax, ay, az] = edge(1);
    let [bx, by, bz] = edge(2);
    let normal = [ay * bz - az * by, az * bx - ax * bz, ax * by - ay * bx];
    let length = normal.iter().map(|value| value * value).sum::<f64>().sqrt();
    if length == 0.0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "degenerate GLB triangle",
        ));
    }
    Ok(normal.map(|value| (value / length) as f32))
}
