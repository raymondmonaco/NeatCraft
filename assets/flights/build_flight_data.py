#!/usr/bin/env python3
"""Rebuilds the airline and aircraft type names that src/flights.rs embeds.

Usage: python3 assets/flights/build_flight_data.py

Source: https://github.com/vradarserver/standing-data (CC0, public domain).
"""
import collections
import csv
import io
import string
import urllib.error
import urllib.request
from pathlib import Path

BASE = "https://raw.githubusercontent.com/vradarserver/standing-data/main/"
OUT = Path(__file__).parent


def rows(path):
    with urllib.request.urlopen(BASE + path, timeout=60) as r:
        return list(csv.DictReader(io.StringIO(r.read().decode("utf-8-sig"))))


def write(name, pairs):
    lines = [k + "\t" + "\t".join(" ".join(p.split()) for p in v.split("\t")) + "\n" for k, v in sorted(pairs.items())]
    (OUT / name).write_text("".join(lines), encoding="utf-8", newline="\n")
    print(name, len(lines))


def main():
    write("airlines.tsv", {r["ICAO"]: r["Name"] for r in rows("airlines/schema-01/airlines.csv") if len(r["ICAO"]) == 3 and r["Name"]})
    types = {}
    for c in string.ascii_uppercase + string.digits:
        try:
            found = rows(f"model-type/schema-01/{c}.csv")
        except urllib.error.HTTPError as e:
            if e.code == 404:
                continue
            raise
        by_code = {}
        for r in found:
            by_code.setdefault(r["ICAO"], []).append(r)
        for code, group in by_code.items():
            # Many types were also built under licence. The original maker has the most entries.
            makers = collections.Counter(r["Manufacturer"].strip() for r in group)
            maker = makers.most_common(1)[0][0]
            r = next(r for r in group if r["Manufacturer"].strip() == maker)
            model = r["Model"].strip()
            name = model if model.lower().startswith(maker.lower()) else f"{maker} {model}"
            # H helicopter, L landplane and so on, then wake class L, M, H or J.
            types[code] = f"{name}\t{r['SpeciesCode']}{r['WakeTurbulenceCode']}"
    write("types.tsv", types)


if __name__ == "__main__":
    main()
