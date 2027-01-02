"""Split a city processor GLB into viewer tiles without cutting buildings."""

import argparse
from collections import defaultdict
from copy import deepcopy
import json
from pathlib import Path
import struct

from city_inputs import ROOT, city_name


def read_glb(path):
    data = path.read_bytes()
    magic, version, length, json_size, kind = struct.unpack_from("<4sIII4s", data)
    binary_start = 20 + json_size
    binary_size, binary_kind = struct.unpack_from("<I4s", data, binary_start)
    if (magic, version, length, kind, binary_kind) != (b"glTF", 2, len(data), b"JSON", b"BIN\0"):
        raise ValueError("Expected a GLB 2.0 with JSON and BIN chunks")
    if binary_start + 8 + binary_size != len(data):
        raise ValueError("Invalid GLB binary chunk length")
    return json.loads(data[20:binary_start]), data[binary_start + 8:]


def write_glb(path, model, payload):
    description = json.dumps(model, separators=(",", ":")).encode()
    description += b" " * (-len(description) % 4)
    binary = bytes(payload) + b"\0" * (-len(payload) % 4)
    path.write_bytes(
        struct.pack("<4sIII4s", b"glTF", 2, 28 + len(description) + len(binary),
                    len(description), b"JSON")
        + description + struct.pack("<I4s", len(binary), b"BIN\0") + binary
    )


def build_tiles(source, destination, dry_run=False):
    model, binary = read_glb(source)
    cells = defaultdict(list)
    coverage = {"lidarDerived": 0, "placeholders": 0}
    for node in model["nodes"]:
        if set(node) - {"mesh", "extras", "name"}:
            raise ValueError("Expected untransformed building nodes from city-processor")
        mesh = model["meshes"][node["mesh"]]
        positions = [model["accessors"][p["attributes"]["POSITION"]] for p in mesh["primitives"]]
        low = [min(a["min"][axis] for a in positions) for axis in range(3)]
        high = [max(a["max"][axis] for a in positions) for axis in range(3)]
        center = [(a + b) / 2 for a, b in zip(low, high)]
        cells[int(center[0] >= 0), int(center[2] >= 0)].append((node, low, high))
        source_type = node["extras"]["heightSource"]
        coverage["lidarDerived"] += source_type == "lidar_derived"
        coverage["placeholders"] += source_type == "estimated"

    if dry_run:
        print(f"Dry run: would split {len(model['nodes'])} buildings from {source} into {len(cells)} tiles in {destination}")
        return

    destination.mkdir(parents=True, exist_ok=True)
    entries = []
    for (column, row), buildings in sorted(cells.items()):
        tile = {key: model[key] for key in ("asset", "materials")}
        for key in ("nodes", "meshes", "accessors", "bufferViews"):
            tile[key] = []
        payload = bytearray()
        views = {}
        accessors = {}

        def copy_accessor(index):
            if index not in accessors:
                accessor = deepcopy(model["accessors"][index])
                source_view = accessor["bufferView"]
                if source_view not in views:
                    view = deepcopy(model["bufferViews"][source_view])
                    if view["buffer"] != 0:
                        raise ValueError("Expected one embedded binary buffer")
                    start = view.get("byteOffset", 0)
                    view["byteOffset"] = len(payload)
                    payload.extend(binary[start:start + view["byteLength"]])
                    views[source_view] = len(tile["bufferViews"])
                    tile["bufferViews"].append(view)
                accessor["bufferView"] = views[source_view]
                accessors[index] = len(tile["accessors"])
                tile["accessors"].append(accessor)
            return accessors[index]

        for source_node, _, _ in buildings:
            node = deepcopy(source_node)
            mesh = deepcopy(model["meshes"][node["mesh"]])
            node["mesh"] = len(tile["meshes"])
            for primitive in mesh["primitives"]:
                primitive["attributes"] = {
                    name: copy_accessor(index) for name, index in primitive["attributes"].items()
                }
                if "indices" in primitive:
                    primitive["indices"] = copy_accessor(primitive["indices"])
            tile["nodes"].append(node)
            tile["meshes"].append(mesh)
        tile["scene"] = 0
        tile["scenes"] = [{"nodes": list(range(len(tile["nodes"])))}]
        tile["buffers"] = [{"byteLength": len(payload)}]
        name = f"{column}-{row}"
        filename = f"{column}-{row}.glb"
        write_glb(destination / filename, tile, payload)
        entries.append({
            "id": name,
            "file": filename,
            "min": [min(low[axis] for _, low, _ in buildings) for axis in range(3)],
            "max": [max(high[axis] for _, _, high in buildings) for axis in range(3)],
            "geometryBytes": len(payload),
        })
    (destination / "manifest.json").write_text(
        json.dumps({"coverage": coverage, "tiles": entries}, indent=2) + "\n"
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", nargs="?", type=Path, help="input GLB path")
    parser.add_argument("destination", nargs="?", type=Path, help="output tiles directory")
    parser.add_argument("--city", type=city_name, help="use this city's public GLB and local sample tiles directory by default")
    parser.add_argument("--dry-run", action="store_true", help="inspect the GLB and report the output without writing tiles")
    args = parser.parse_args()
    source = args.source
    destination = args.destination
    if args.city is None and (source is None or destination is None):
        parser.error("Pass both source and destination, or specify --city for default paths.")
    if source is None:
        city_dir = ROOT / "apps" / "viewer" / "public" / "cities" / args.city
        candidates = sorted(path for path in city_dir.glob("*.glb") if path.is_file())
        if not candidates:
            parser.error(f"No GLB found in {city_dir}")
        if len(candidates) > 1:
            names = ", ".join(path.name for path in candidates)
            parser.error(f"Multiple GLBs found in {city_dir}: {names}. Pass a source path.")
        source = candidates[0]
    if destination is None:
        destination = ROOT / "data" / "processed" / f"{args.city}-sample-tiles"
    build_tiles(source, destination, args.dry_run)
