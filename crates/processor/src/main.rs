use std::path::Path;
use std::process::ExitCode;

use city_processor::{process_dataset, BuildingHeight, ProcessRequest};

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
    let (paths, estimated_height_metres) = match args.as_slice() {
        [footprints, sample, output] => ([footprints, sample, output], None),
        [footprints, sample, output, flag, height] if flag == "--estimate-height-metres" => (
            [footprints, sample, output],
            Some(height.to_str().ok_or("Height must be a number")?.parse()?),
        ),
        _ => return Err("Usage: city-processor <footprints.geojson> <sample.toml> <output.glb> [--estimate-height-metres <height>]".into()),
    };
    let [footprints, sample_metadata, output_glb] = paths.map(Path::new);
    let result = process_dataset(&ProcessRequest {
        footprints,
        sample_metadata,
        estimated_height_metres,
        output_glb,
    })?;
    let estimates = result
        .buildings
        .iter()
        .filter(|building| matches!(building.height, BuildingHeight::Estimated(_)))
        .count();
    for warning in &result.skipped {
        eprintln!("Skipped: {warning}");
    }
    println!(
        "Exported {} buildings ({} estimated heights) to {}",
        result.buildings.len(),
        estimates,
        result.glb.display()
    );
    Ok(())
}
