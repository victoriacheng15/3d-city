use std::path::{Path, PathBuf};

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
    pub output_glb: &'a Path,
}

#[derive(Debug)]
pub struct ProcessOutput {
    pub glb: PathBuf,
    pub buildings: Vec<BuildingMetadata>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ProcessError {
    NotImplemented,
}

pub fn process_dataset(_request: &ProcessRequest<'_>) -> Result<ProcessOutput, ProcessError> {
    Err(ProcessError::NotImplemented)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stub_returns_no_asset_for_synthetic_footprints() {
        let request = ProcessRequest {
            footprints: Path::new(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../apps/viewer/public/synthetic-footprint.geojson"
            )),
            sample_metadata: Path::new("../../data/metadata/vancouver-downtown.toml"),
            output_glb: Path::new("sample.glb"),
        };

        assert!(request.footprints.is_file());
        assert!(matches!(
            process_dataset(&request),
            Err(ProcessError::NotImplemented)
        ));
    }
}
