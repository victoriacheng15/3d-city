use std::path::Path;
use std::process::ExitCode;

use city_processor::{
    export_areas, export_footprints, process_dataset, BuildingHeight, ProcessError, ProcessRequest,
};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if let [mode, input, output, east, north] = args.as_slice() {
        let export: Option<fn(&Path, &Path, [f64; 2]) -> Result<(), ProcessError>> =
            match mode.to_str() {
                Some("footprints") => Some(export_footprints),
                Some("areas") => Some(export_areas),
                _ => None,
            };
        if let Some(export) = export {
            export(
                Path::new(input),
                Path::new(output),
                [
                    east.to_str().ok_or("Invalid easting")?.parse()?,
                    north.to_str().ok_or("Invalid northing")?.parse()?,
                ],
            )?;
            return Ok(());
        }
    }
    let [footprints, sample_metadata, output_glb, options @ ..] = args.as_slice() else {
        return Err("Usage: city-processor <footprints.geojson> <sample.toml> <output.glb> [--estimate-height-metres <height>] [--lidar-las <tile.las>]...".into());
    };
    let mut flags = options.chunks_exact(2);
    let mut estimated_height_metres = None;
    let mut lidar_tiles = Vec::new();
    for pair in &mut flags {
        match pair[0].to_str() {
            Some("--estimate-height-metres") if estimated_height_metres.is_none() => {
                estimated_height_metres =
                    Some(pair[1].to_str().ok_or("Height must be a number")?.parse()?);
            }
            Some("--lidar-las") => {
                let path = Path::new(&pair[1]);
                if lidar_tiles.contains(&path) {
                    return Err(format!("Duplicate LAS tile: {}", path.display()).into());
                }
                lidar_tiles.push(path);
            }
            _ => {
                return Err(
                    format!("Unknown or duplicate option: {}", pair[0].to_string_lossy()).into(),
                )
            }
        }
    }
    if !flags.remainder().is_empty() {
        return Err("Option is missing its value".into());
    }
    let [footprints, sample_metadata, output_glb] =
        [footprints, sample_metadata, output_glb].map(Path::new);
    let result = process_dataset(&ProcessRequest {
        footprints,
        sample_metadata,
        estimated_height_metres,
        lidar_tiles: &lidar_tiles,
        output_glb,
    })?;
    let estimates = result
        .buildings
        .iter()
        .filter(|building| matches!(building.height, BuildingHeight::Estimated(_)))
        .count();
    let derived = result
        .buildings
        .iter()
        .filter(|building| matches!(building.height, BuildingHeight::LidarDerived(_)))
        .count();
    for warning in &result.skipped {
        eprintln!("Skipped: {warning}");
    }
    println!(
        "Exported {} buildings ({} LiDAR-derived heights, {} placeholders) to {}",
        result.buildings.len(),
        derived,
        estimates,
        result.glb.display()
    );
    Ok(())
}
