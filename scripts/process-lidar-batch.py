"""Export local LiDAR ZIPs into 250 m GLBs using 500 m processing squares."""

# From the repo root:
#   cargo build --release -p city-processor
#   make process CITY=<city>

import json
import math
from pathlib import Path
import shutil
import struct
import subprocess
import sys
from tempfile import TemporaryDirectory
from zipfile import ZipFile

from city_inputs import ROOT, city_inputs

SCRATCH = ROOT / "data" / "intermediate"
SCRATCH_LIMIT = 12 * 1024**3
HALF_EXTENT = 250
LIDAR_MARGIN = 112


def archive_info(path):
    with ZipFile(path) as archive:
        members = [m for m in archive.infolist() if m.filename.lower().endswith(".las")]
        if not members:
            return None
        if len(members) != 1:
            raise ValueError(f"Expected one LAS member in {path.name}")
        member = members[0]
        with archive.open(member) as source:
            header = source.read(375)
    if len(header) != 375 or header[:4] != b"LASF":
        raise ValueError(f"Invalid LAS header in {path.name}")
    east_max, east_min, north_max, north_min = struct.unpack_from("<4d", header, 179)
    bounds = (east_min, north_min, east_max, north_max)
    if not all(map(math.isfinite, bounds)) or east_min > east_max or north_min > north_max:
        raise ValueError(f"Invalid LAS bounds in {path.name}")
    return member.filename, member.file_size, header, bounds


def source_tile_id(bounds):
    east, north = bounds[:2]
    return f"{math.floor(east / 1000) * 1000}_{math.floor(north / 1000) * 1000}"


def overlaps(bounds, east, north):
    limit = HALF_EXTENT + LIDAR_MARGIN
    left, bottom, right, top = bounds
    return left < east + limit and right > east - limit and bottom < north + limit and top > north - limit


def run(city):
    archives = {}
    for path in sorted(city.raw.iterdir()):
        if path.is_file() and path.suffix.lower() == ".zip":
            info = archive_info(path)
            if info is not None:
                archives[path] = info
    if not archives:
        raise SystemExit(f"No LiDAR ZIPs in {city.raw}")
    source_ids = {path: source_tile_id(info[3]) for path, info in archives.items()}
    if len(set(source_ids.values())) != len(source_ids):
        raise SystemExit("Multiple LiDAR ZIPs map to the same source tile. Check the input batch.")
    paths = sorted(archives, key=source_ids.__getitem__)
    if not city.footprints.is_file():
        raise SystemExit(f"Missing building footprints: {city.footprints}")
    planned = []
    reused = 0
    for path in paths:
        tile_east, tile_north = map(int, source_ids[path].split("_"))
        for dx, dy in ((250, 250), (750, 250), (250, 750), (750, 750)):
            east, north = tile_east + dx, tile_north + dy
            cell = city.processed / f"{east - HALF_EXTENT}_{north - HALF_EXTENT}"
            record = cell / "cell.json"
            neighbors = [p for p in paths if overlaps(archives[p][3], east, north)]
            inputs = {"centerUtm": [east, north], "sourceTiles": [source_ids[p] for p in neighbors]}
            if record.is_file() and json.loads(record.read_text()) == inputs:
                if not city.dry_run:
                    print(f"{cell.name}: already processed", flush=True)
                reused += 1
            else:
                planned.append((cell, inputs, neighbors))

    if city.dry_run:
        print(f"Dry run for {city.name}: read {city.footprints}")
        print(f"LiDAR ZIPs in {city.raw}: {len(paths)}")
        for path in paths:
            print(f"  {path.name}")
        print(f"Would process {len(planned)} squares and reuse {reused} in {city.processed}")
        return

    city.processed.mkdir(parents=True, exist_ok=True)
    SCRATCH.mkdir(parents=True, exist_ok=True)
    existing = {}
    for path, (_, size, header, _) in archives.items():
        las = path.with_suffix(".las")
        if las.is_file() and las.stat().st_size == size:
            with las.open("rb") as source:
                if source.read(len(header)) == header:
                    existing[path] = las

    with TemporaryDirectory(prefix="lidar-", dir=SCRATCH) as directory:
        scratch = Path(directory)
        scene = scratch / "scene.glb"
        metadata = scratch / "cell.toml"
        for cell, inputs, neighbors in planned:
            record = cell / "cell.json"
            east, north = inputs["centerUtm"]
            needed = {scratch / p.with_suffix(".las").name for p in neighbors if p not in existing}
            for las in scratch.glob("*.las"):
                if las not in needed:
                    las.unlink()
            missing = sum(archives[p][1] for p in neighbors
                          if p not in existing and not (scratch / p.with_suffix(".las").name).exists())
            used = sum(p.stat().st_size for p in scratch.glob("*.las"))
            if used + missing > SCRATCH_LIMIT or missing > shutil.disk_usage(scratch).free:
                raise ValueError(f"Insufficient scratch space for {cell.name}")
            command = [
                ROOT / "target" / "release" / "city-processor",
                city.footprints, metadata, scene,
                "--estimate-height-metres", "12",
            ]
            metadata.write_text(
                f'sample_crs = "EPSG:26910"\ncenter_utm_metres = [{east}, {north}]\n'
                f'half_extent_metres = {HALF_EXTENT}\n'
            )
            for neighbor in neighbors:
                las = existing.get(neighbor, scratch / neighbor.with_suffix(".las").name)
                if not las.exists():
                    member, *_ = archives[neighbor]
                    with ZipFile(neighbor) as archive, archive.open(member) as source, las.open("wb") as output:
                        shutil.copyfileobj(source, output, 1024 * 1024)
                command.extend(("--lidar-las", las))

            result = subprocess.run(command, capture_output=True, text=True)
            cell.mkdir(exist_ok=True)
            if result.returncode == 0:
                with TemporaryDirectory(dir=cell) as staging:
                    staging = Path(staging)
                    subprocess.run([sys.executable, ROOT / "scripts" / "split-viewer-tiles.py",
                                    scene, staging], check=True)
                    files = list(staging.glob("*.glb"))
                    manifest = json.loads((staging / "manifest.json").read_text())
                    if not files or {f.name for f in files} != {t["file"] for t in manifest["tiles"]}:
                        raise ValueError(f"Incomplete tile output for {cell.name}")
                    (cell / "cell.json").unlink(missing_ok=True)
                    for old in cell.glob("*.glb"):
                        if old.name not in {f.name for f in files}:
                            old.unlink()
                    for file in staging.iterdir():
                        file.replace(cell / file.name)
                scene.unlink()
                print(f"{cell.name}: {len(files)} tiles. {result.stdout.strip()}", flush=True)
            elif "No buildings could be exported" in result.stderr:
                for old in cell.glob("*.glb"):
                    old.unlink()
                (cell / "manifest.json").unlink(missing_ok=True)
                print(f"{cell.name}: no buildings", flush=True)
            else:
                raise RuntimeError(f"{cell.name}: {result.stderr.strip()}")
            temporary = record.with_suffix(".tmp")
            temporary.write_text(json.dumps(inputs, indent=2) + "\n")
            temporary.replace(record)


if __name__ == "__main__":
    run(city_inputs(__doc__))
