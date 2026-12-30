#!/usr/bin/env python3
"""Rebuilds the offline map data that src/map_view.rs embeds.

Usage: python3 assets/map/build_map_data.py   (needs network access to raw.githubusercontent.com)

Sources, all public domain:
  - Natural Earth 1:50m land, lakes, borders and 1:10m populated places
  - OurAirports airports.csv

world.bin layout (little endian): b"NCW1", then five layers in the order of LAYERS.
Each layer is u32 path_count, then per path: u32 point_count, i32 lon, i32 lat for the first
point and i16 dlon, dlat for each later one. Units are 1/10000 degree.
"""
import csv
import io
import json
import struct
import urllib.request
from pathlib import Path

NE = "https://raw.githubusercontent.com/nvkelso/natural-earth-vector/master/geojson/"
AIRPORTS = "https://raw.githubusercontent.com/davidmegginson/ourairports-data/main/airports.csv"
LAYERS = [
    "ne_50m_land",
    "ne_50m_lakes",
    "ne_50m_admin_0_boundary_lines_land",
    "ne_50m_admin_1_states_provinces_lines",
]
OUT = Path(__file__).parent
SCALE = 10_000
MAX_STEP = 32_000


def get(url):
    with urllib.request.urlopen(url, timeout=120) as r:
        return r.read().decode("utf-8")


def paths(geom):
    kind, c = geom["type"], geom["coordinates"]
    if kind == "LineString":
        yield c
    elif kind in ("MultiLineString", "Polygon"):
        yield from c
    elif kind == "MultiPolygon":
        for poly in c:
            yield from poly


def encode(path):
    pts = [(round(p[0] * SCALE), round(p[1] * SCALE)) for p in path]
    out = [pts[0]]
    for x, y in pts[1:]:
        px, py = out[-1]
        # Long edges are split so that every step fits an i16.
        n = max(abs(x - px), abs(y - py)) // MAX_STEP + 1
        for i in range(1, n + 1):
            q = (px + (x - px) * i // n, py + (y - py) * i // n)
            if q != out[-1]:
                out.append(q)
    buf = struct.pack("<Iii", len(out), *out[0])
    for a, b in zip(out, out[1:]):
        buf += struct.pack("<hh", b[0] - a[0], b[1] - a[1])
    return buf


def main():
    blob = b"NCW1"
    for name in LAYERS:
        feats = json.loads(get(f"{NE}{name}.geojson"))["features"]
        enc = [encode(p) for f in feats if f["geometry"] for p in paths(f["geometry"])]
        blob += struct.pack("<I", len(enc)) + b"".join(enc)
    (OUT / "world.bin").write_bytes(blob)

    feats = json.loads(get(f"{NE}ne_10m_populated_places_simple.geojson"))["features"]
    rows = []
    for f in feats:
        p = f["properties"]
        rows.append((p["min_zoom"], -int(p["pop_max"] or 0), p["name"], p["latitude"], p["longitude"]))
    rows.sort()
    with open(OUT / "places.tsv", "w", encoding="utf-8", newline="\n") as fh:
        for z, _, name, lat, lon in rows:
            fh.write(f"{z:.1f}\t{lat:.3f}\t{lon:.3f}\t{name}\n")

    n = 0
    with open(OUT / "airports.tsv", "w", encoding="utf-8", newline="\n") as fh:
        air = [a for a in csv.DictReader(io.StringIO(get(AIRPORTS))) if a["iata_code"] and a["type"] in ("large_airport", "medium_airport")]
        air.sort(key=lambda a: (a["type"], a["scheduled_service"] != "yes", a["iata_code"]))
        for a in air:
            size = "L" if a["type"] == "large_airport" else ("M" if a["scheduled_service"] == "yes" else "S")
            icao = a["icao_code"] or a["gps_code"] or a["ident"]
            fields = [size, a["iata_code"], icao, f'{float(a["latitude_deg"]):.4f}', f'{float(a["longitude_deg"]):.4f}', a["name"], a["municipality"], a["iso_country"]]
            fh.write("\t".join(x.replace("\t", " ") for x in fields) + "\n")
            n += 1
    print(f"world.bin {len(blob)} bytes, {len(rows)} places, {n} airports")


if __name__ == "__main__":
    main()
