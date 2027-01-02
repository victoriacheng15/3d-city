"""Resolve a city's input files and output paths for the offline tools."""

import argparse
from dataclasses import dataclass
import json
from pathlib import Path
import re
import tomllib

ROOT = Path(__file__).resolve().parents[1]


@dataclass(frozen=True)
class CityInputs:
    name: str
    raw: Path
    footprints: Path
    processed: Path
    assets: Path
    center_utm: tuple[float, float] | None
    dry_run: bool = False
    green_spaces: Path | None = None


def city_name(name):
    if not re.fullmatch(r"[a-z][a-z0-9]*(?:-[a-z0-9]+)*", name):
        raise argparse.ArgumentTypeError("City must be a lowercase folder name")
    return name


def find_footprints(raw, green_spaces=None):
    candidates = []
    for path in sorted(raw.glob("*.geojson")):
        if path == green_spaces:
            continue
        with path.open() as source:
            data = json.load(source)
        if data.get("type") != "FeatureCollection":
            continue
        for feature in data.get("features", []):
            if (feature.get("geometry") or {}).get("type") in {"Polygon", "MultiPolygon"}:
                if "lidar_url" not in (feature.get("properties") or {}):
                    candidates.append(path)
                break
    if len(candidates) != 1:
        found = ", ".join(path.name for path in candidates) or "none"
        raise ValueError(f"Expected one footprint GeoJSON in {raw}, found {found}. Pass --footprints PATH.")
    return candidates[0]


def city_inputs(description):
    parser = argparse.ArgumentParser(description=description)
    parser.add_argument("city", type=city_name, help="City folder name")
    parser.add_argument("--footprints", type=Path, help="explicit footprint GeoJSON path")
    parser.add_argument("--dry-run", action="store_true", help="check inputs and report planned work without writing files")
    args = parser.parse_args()
    name = args.city
    config_path = ROOT / "data" / "metadata" / "cities" / f"{name}.toml"
    config = tomllib.loads(config_path.read_text()) if config_path.is_file() else {}
    raw = ROOT / config.get("raw_directory", f"data/raw/{name}")
    center = config.get("center_utm_metres")
    green_spaces = raw / config["green_spaces"] if "green_spaces" in config else None
    try:
        footprints = args.footprints or find_footprints(raw, green_spaces)
    except (ValueError, OSError) as error:
        parser.error(str(error))
    return CityInputs(
        name=name,
        raw=raw,
        footprints=footprints,
        processed=ROOT / "data" / "processed" / name,
        assets=ROOT / "apps" / "viewer" / "public" / "cities" / name,
        center_utm=None if center is None else tuple(center),
        dry_run=args.dry_run,
        green_spaces=green_spaces,
    )
