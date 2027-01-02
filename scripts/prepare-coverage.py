"""Prepare a city's GLBs, flat footprints, and manifests for the viewer."""

import json
import shutil
import subprocess

from city_inputs import ROOT, city_inputs


def prepare(city):
    destination = city.assets / "tiles"
    cells = [
        (path.parent, json.loads(path.read_text())["centerUtm"])
        for path in sorted(city.processed.glob("*/cell.json"))
    ]
    if not city.footprints.is_file():
        raise SystemExit(f"Missing building footprints: {city.footprints}")
    if city.center_utm is not None:
        origin_east, origin_north = city.center_utm
    elif cells:
        origin_east, origin_north = (
            (min(values) + max(values)) / 2 for values in zip(*(center for _, center in cells))
        )
    else:
        raise SystemExit(
            f"Set center_utm_metres in data/metadata/cities/{city.name}.toml for a flat-only city."
        )
    result = {
        "coverage": {"lidarDerived": 0, "placeholders": 0},
        "squares": [],
        "tiles": [],
    }
    copies = []
    for cell, (east, north) in cells:
        x, z = east - origin_east, origin_north - north
        result["squares"].append([x, z])
        manifest = cell / "manifest.json"
        if not manifest.is_file():
            continue
        processed = json.loads(manifest.read_text())
        for key, count in processed["coverage"].items():
            result["coverage"][key] += count
        target = destination / cell.name
        for tile in processed["tiles"]:
            filename = tile["file"]
            source = cell / filename
            if not source.is_file():
                raise SystemExit(f"Missing processed GLB: {source}")
            copies.append((source, target / filename))
            offset = [x, 0, z]
            result["tiles"].append({
                **tile,
                "id": f"{cell.name}/{filename}",
                "file": f"{cell.name}/{filename}",
                "offset": offset,
                "min": [point + shift for point, shift in zip(tile["min"], offset)],
                "max": [point + shift for point, shift in zip(tile["max"], offset)],
            })

    green_spaces = city.green_spaces if city.green_spaces and city.green_spaces.is_file() else None
    if city.dry_run:
        print(f"Dry run for {city.name}: read {city.footprints}")
        print(f"Would export footprints and prepare {len(copies)} GLBs from {len(cells)} squares in {city.assets}")
        if green_spaces:
            print(f"Would export green spaces from {green_spaces}")
        return

    subprocess.run([
        ROOT / "target" / "release" / "city-processor", "footprints",
        city.footprints, city.assets / "footprints", str(origin_east), str(origin_north),
    ], check=True)
    if green_spaces:
        subprocess.run([
            ROOT / "target" / "release" / "city-processor", "areas",
            green_spaces, city.assets / "green-spaces.json", str(origin_east), str(origin_north),
        ], check=True)
    for source, target in copies:
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, target)
    destination.mkdir(parents=True, exist_ok=True)
    output = destination / "manifest.json"
    temporary = output.with_suffix(".tmp")
    temporary.write_text(json.dumps(result, separators=(",", ":")) + "\n")
    temporary.replace(output)
    print(f"Prepared {len(result['tiles'])} tiles from {len(cells)} squares")


if __name__ == "__main__":
    prepare(city_inputs(__doc__))
