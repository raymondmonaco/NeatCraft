# Undersea cable data

`cables.json` holds undersea communication cables from [OpenStreetMap](https://www.openstreetmap.org/copyright),
© OpenStreetMap contributors. It is made available under the
[Open Database License 1.0](https://opendatacommons.org/licenses/odbl/1-0/), not under the MIT license
that covers the rest of NeatCraft. If you share a changed version of this file, share it under the same license.

It was built by `build_cables.py` from the Overture Maps release 2026-12-16.0. The lines are simplified to
about 1 km, segments with the same name are joined, and cables marked as disused are left out.

Each entry has a name (`n`) and lines of `[lon, lat]` points (`p`). It can also have an operator (`o`), the
year it entered service (`y`), and `g`, which is true where the mappers say that part of the route is a guess.

# Infrastructure

`sites.tsv` holds nuclear and large hydro plants, spaceports and naval bases from
[Wikidata](https://www.wikidata.org), which is public domain (CC0). `build_sites.py` rebuilds it. The ports
and straits in it are a list kept in that script.

# Test data

`test-wind.grb2` is one wind field from the NOAA GFS run of 2026-12-29 18:00 UTC (public domain). The tests
use it to check the GRIB2 decoder against ecCodes. It isn't part of the app.
