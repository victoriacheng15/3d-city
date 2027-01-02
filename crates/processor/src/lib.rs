//! Offline city asset processor. Vancouver is the first sample dataset;
//! input paths and sample bounds come from the request and its metadata.

use std::io::{self, Write};
use std::path::{Path, PathBuf};

mod dataset;
mod glb;
mod lidar;
mod projection;

#[derive(Debug, PartialEq)]
pub enum BuildingHeight {
    SourceProvided(f64),
    LidarDerived(f64),
    Estimated(f64),
    Missing,
}

#[derive(Debug, PartialEq)]
pub struct BuildingMetadata {
    pub id: String,
    pub ground_elevation_metres: Option<f64>,
    pub height: BuildingHeight,
}

#[derive(Debug)]
pub struct ProcessRequest<'a> {
    pub footprints: &'a Path,
    pub sample_metadata: &'a Path,
    pub lidar_tiles: &'a [&'a Path],
    pub estimated_height_metres: Option<f64>,
    pub output_glb: &'a Path,
}

#[derive(Debug)]
pub struct ProcessOutput {
    pub glb: PathBuf,
    pub skipped: Vec<String>,
    pub buildings: Vec<BuildingMetadata>,
}

#[derive(Debug)]
pub enum ProcessError {
    Io(io::Error),
    InvalidInput(String),
}

impl From<io::Error> for ProcessError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl std::fmt::Display for ProcessError {
    fn fmt(&self, output: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => error.fmt(output),
            Self::InvalidInput(message) => output.write_str(message),
        }
    }
}

impl std::error::Error for ProcessError {}

pub use dataset::{export_footprints, process_dataset};

/// Export one already-clipped and triangulated footprint in local metres.
/// Ground is relative to the scene origin. Absolute elevation stays in metadata.
pub fn export_building_glb(
    output: impl Write,
    building: &BuildingMetadata,
    rings: &[Vec<[f32; 2]>],
    roof: &[[[f32; 2]; 3]],
    ground: f32,
) -> io::Result<()> {
    let height = match building.height {
        BuildingHeight::SourceProvided(height)
        | BuildingHeight::LidarDerived(height)
        | BuildingHeight::Estimated(height) => height,
        BuildingHeight::Missing => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "building height is missing",
            ));
        }
    };
    let positions = city_geometry::extrude(rings, roof, ground, height as f32)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid building mesh"))?;
    glb::write_glb(output, &[(building, &positions)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exports_triangles_and_height_provenance() {
        let [a, b, c, d] = [[0., 0.], [10., 0.], [10., 10.], [0., 10.]];
        let building = BuildingMetadata {
            id: "synthetic-1".into(),
            ground_elevation_metres: Some(22.0),
            height: BuildingHeight::Estimated(12.0),
        };
        let mut bytes = Vec::new();
        export_building_glb(
            &mut bytes,
            &building,
            &[vec![a, b, c, d]],
            &[[a, b, c], [a, c, d]],
            0.0,
        )
        .unwrap();
        assert_eq!(&bytes[..4], b"glTF");
        let read_u32 =
            |offset| u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap()) as usize;
        assert_eq!(read_u32(4), 2);
        assert_eq!(read_u32(8), bytes.len());
        let json_end = 20 + read_u32(12);
        let document: serde_json::Value = serde_json::from_slice(&bytes[20..json_end]).unwrap();
        assert_eq!(document["nodes"][0]["extras"]["buildingId"], "synthetic-1");
        assert_eq!(document["nodes"][0]["extras"]["heightSource"], "estimated");
        assert_eq!(document["accessors"][0]["count"], 30);
        assert_eq!(document["accessors"][0]["max"][1], 12.0);
        assert_eq!(
            document["meshes"][0]["primitives"][0]["attributes"]["NORMAL"],
            1
        );
        assert_eq!(
            document["meshes"][0]["primitives"][0]["attributes"]["COLOR_0"],
            2
        );
        assert_eq!(read_u32(json_end), 30 * 36);
    }

    #[test]
    fn processes_the_geojson_fixture() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let output =
            std::env::temp_dir().join(format!("vancouver-fixture-{}.glb", std::process::id()));
        let request = ProcessRequest {
            footprints: &Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/footprint.geojson"),
            sample_metadata: &root.join("data/metadata/vancouver-downtown.toml"),
            lidar_tiles: &[],
            estimated_height_metres: None,
            output_glb: &output,
        };
        let result = process_dataset(&request).unwrap();
        let bytes = std::fs::read(&output).unwrap();
        std::fs::remove_file(output).unwrap();
        assert_eq!(result.buildings.len(), 1);
        assert_eq!(
            result.buildings[0].height,
            BuildingHeight::SourceProvided(12.0)
        );
        assert!(result.skipped.is_empty());
        assert_eq!(&bytes[..4], b"glTF");
    }
}
