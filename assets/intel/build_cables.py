#!/usr/bin/env python3
"""Builds cables.json, the undersea cable layer of the Intel section.

The data is OpenStreetMap's, read from an Overture Maps release (their "infrastructure" files keep
the OpenStreetMap tags). Needs `pip install requests pyarrow shapely` and downloads about 3 GB.

    python3 build_cables.py 2026-12-16.0 [cache.parquet]

With a cache path, the filtered rows are kept there and reused by the next run.
"""
import io, json, os, re, sys, time
from concurrent.futures import ThreadPoolExecutor

import pyarrow as pa, pyarrow.compute as pc, pyarrow.parquet as pq, requests
from shapely import wkb

BUCKET = "https://overturemaps-us-west-2.s3.us-west-2.amazonaws.com/"
CLASS = "communication_line"
HERE = os.path.dirname(os.path.abspath(__file__))


class Remote(io.RawIOBase):
    """A file on the web, read in ranges."""

    def __init__(self, url, size):
        self.url, self.size, self.at, self.http = url, size, 0, requests.Session()

    def readable(self):
        return True

    def seekable(self):
        return True

    def tell(self):
        return self.at

    def seek(self, off, whence=0):
        self.at = {0: off, 1: self.at + off, 2: self.size + off}[whence]
        return self.at

    def read(self, n=-1):
        n = self.size - self.at if n < 0 else n
        if n == 0:
            return b""
        for attempt in range(5):
            try:
                r = self.http.get(self.url, headers={"Range": f"bytes={self.at}-{self.at + n - 1}"}, timeout=60)
                r.raise_for_status()
                break
            except requests.RequestException:
                if attempt == 4:
                    raise
                time.sleep(1 + attempt)
        self.at += len(r.content)
        return r.content


def lines_in(item):
    key, size = item
    pf = pq.ParquetFile(Remote(BUCKET + key, int(size)))
    md, out = pf.metadata, []
    col = next(i for i in range(md.num_columns) if md.row_group(0).column(i).path_in_schema == "class")
    for g in range(md.num_row_groups):
        st = md.row_group(g).column(col).statistics
        if st and st.has_min_max and not (st.min <= CLASS <= st.max):
            continue
        mask = pc.equal(pf.read_row_group(g, columns=["class"])["class"], CLASS)
        if pc.any(mask).as_py():
            out.append(pf.read_row_group(g, columns=["names", "source_tags", "geometry"]).filter(mask))
    return out


def download(release):
    prefix = f"release/{release}/theme=base/type=infrastructure/"
    listing = requests.get(BUCKET, params={"list-type": "2", "prefix": prefix}, timeout=60).text
    files = re.findall(r"<Key>(.*?)</Key>.*?<Size>(\d+)</Size>", listing)
    with ThreadPoolExecutor(12) as ex:
        return pa.concat_tables([t for ts in ex.map(lines_in, files) for t in ts])


def main():
    release, cache = sys.argv[1], sys.argv[2] if len(sys.argv) > 2 else None
    if cache and os.path.exists(cache):
        rows = pq.read_table(cache)
    else:
        rows = download(release)
        if cache:
            pq.write_table(rows, cache)

    cables = {}
    for n, row in enumerate(rows.to_pylist()):
        t = dict(row["source_tags"] or [])
        at_sea = t.get("submarine") == "yes" or t.get("location") == "underwater" or t.get("seamark:type") == "cable_submarine"
        # Pipelines and power cables sometimes carry a communication tag too.
        if not at_sea or "power" in t or "pipeline" in t.get("seamark:type", "") or t.get("disused") == "yes" or t.get("abandoned") == "yes":
            continue
        g = wkb.loads(row["geometry"])
        if not g.geom_type.endswith("LineString"):
            continue
        parts = []
        for line in getattr(g.simplify(0.01), "geoms", None) or [g.simplify(0.01)]:
            pts = [[round(x, 3), round(y, 3)] for x, y in line.coords]
            pts = [p for i, p in enumerate(pts) if i == 0 or p != pts[i - 1]]
            if len(pts) > 1:
                parts.append(pts)
        if not parts:
            continue
        name = (row["names"] or {}).get("primary") or t.get("seamark:name") or t.get("seamark:cable_submarine:name")
        if not name and g.length < 0.3:
            continue  # short unnamed stubs
        name = re.sub(r"\s+", " ", name).strip() if name else None
        c = cables.setdefault(name or n, {"n": name or "Unnamed cable", "p": []})
        c["p"] += parts
        if t.get("operator"):
            c.setdefault("o", t["operator"].strip())
        year = re.match(r"(19|20)\d\d", t.get("start_date", ""))
        if year:
            c.setdefault("y", int(year[0]))
        if "speculative" in (t.get("note", "") + t.get("comment", "")).lower() or "not known" in t.get("fixme", ""):
            c["g"] = True

    out = sorted(cables.values(), key=lambda c: (-sum(len(p) for p in c["p"]), c["n"]))
    with open(os.path.join(HERE, "cables.json"), "w", encoding="utf-8") as f:
        f.write("[\n" + ",\n".join(json.dumps(c, ensure_ascii=False, separators=(",", ":")) for c in out) + "\n]\n")
    print(len(out), "cables,", sum(c["n"] == "Unnamed cable" for c in out), "unnamed,", sum(bool(c.get("g")) for c in out), "with a guessed route")


main()
