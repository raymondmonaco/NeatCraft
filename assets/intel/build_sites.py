#!/usr/bin/env python3
"""Builds sites.tsv: nuclear and hydro plants, spaceports and naval bases from Wikidata (CC0),
plus the ports and straits listed below. Run it from this folder: python3 build_sites.py"""
import json, re, urllib.parse, urllib.request

LABEL = 'SERVICE wikibase:label{bd:serviceParam wikibase:language "en".}'
COMMON = "wdt:P625 ?c. OPTIONAL{?x wdt:P17/wdt:P297 ?cc}"
STATE = "OPTIONAL{?x wdt:P5817 ?u. ?u rdfs:label ?stl FILTER(lang(?stl)='en')}"
QUERIES = {
    "nuclear": f"SELECT ?x ?xLabel (SAMPLE(?c) AS ?at) (SAMPLE(?cc) AS ?land) (MAX(?p) AS ?cap) (MIN(?s) AS ?start) (MAX(?r) AS ?ret) (GROUP_CONCAT(DISTINCT ?stl;separator='|') AS ?st) WHERE {{ ?x wdt:P31/wdt:P279* wd:Q134447; {COMMON} OPTIONAL{{?x wdt:P2109 ?p}} OPTIONAL{{?x wdt:P729 ?s}} OPTIONAL{{?x wdt:P730 ?r}} {STATE} {LABEL}}} GROUP BY ?x ?xLabel",
    "hydro": f"SELECT ?x ?xLabel (SAMPLE(?c) AS ?at) (SAMPLE(?cc) AS ?land) (MAX(?p) AS ?cap) (GROUP_CONCAT(DISTINCT ?stl;separator='|') AS ?st) WHERE {{ ?x wdt:P31/wdt:P279* wd:Q15911738; wdt:P2109 ?p; {COMMON} FILTER(?p>=1500 && ?p<30000) {STATE} {LABEL}}} GROUP BY ?x ?xLabel",
    "space": f"SELECT ?x ?xLabel (SAMPLE(?c) AS ?at) (SAMPLE(?cc) AS ?land) WHERE {{ ?x wdt:P31/wdt:P279* wd:Q194188; {COMMON} {LABEL}}} GROUP BY ?x ?xLabel",
    "naval": f"SELECT ?x ?xLabel (SAMPLE(?c) AS ?at) (SAMPLE(?cc) AS ?land) (COUNT(DISTINCT ?sl) AS ?wikis) WHERE {{ ?x wdt:P31 wd:Q1324633; {COMMON} ?sl schema:about ?x. {LABEL}}} GROUP BY ?x ?xLabel",
}
# Wikidata doesn't say which launch sites are in use, so these are picked by name.
SPACE = ["Baikonur", "Vostochny", "Plesetsk", "Xichang", "Wenchang Satellite", "Wenchang Commercial", "Taiyuan", "Jiuquan", "Vandenberg", "Cape Canaveral Space", "Kennedy Space", "Wallops", "Starbase", "Tanegashima", "Uchinoura", "Satish Dhawan", "Guiana Space", "Mahia", "Rocket Lab Launch", "Naro", "Semnan", "Sohae", "Palmachim", "Kodiak", "Pacific Spaceport", "Andøya", "Esrange", "SaxaVord", "Alcântara", "Bowen Orbital"]
CLOSED_BASES = ["Subic", "Porkkala", "Olavsvern", "Karljohansvern", "Kangilinnguit", "Camp Thunder", "Hanko", "Ushuaia"]
PORTS = """Shanghai|CN|30.63|122.07;Singapore|SG|1.26|103.80;Ningbo-Zhoushan|CN|29.93|121.85;Shenzhen (Yantian)|CN|22.57|114.27;Guangzhou (Nansha)|CN|22.63|113.68;Qingdao|CN|36.02|120.22;Busan|KR|35.08|128.83;Tianjin|CN|38.98|117.78;Hong Kong|HK|22.34|114.13;Rotterdam|NL|51.95|4.10;Antwerp|BE|51.28|4.31;Hamburg|DE|53.53|9.92;Bremerhaven|DE|53.59|8.54;Jebel Ali|AE|25.01|55.06;Port Klang|MY|3.00|101.36;Tanjung Pelepas|MY|1.36|103.55;Kaohsiung|TW|22.56|120.31;Xiamen|CN|24.45|118.03;Los Angeles|US|33.74|-118.26;Long Beach|US|33.75|-118.21;New York and New Jersey|US|40.68|-74.15;Savannah|US|32.12|-81.14;Houston|US|29.68|-95.00;Colombo|LK|6.95|79.84;Tanger Med|MA|35.88|-5.50;Algeciras|ES|36.13|-5.44;Valencia|ES|39.44|-0.32;Piraeus|GR|37.94|23.62;Felixstowe|GB|51.95|1.31;Le Havre|FR|49.47|0.15;Santos|BR|-23.96|-46.31;Mundra|IN|22.74|69.70;Nhava Sheva|IN|18.95|72.95;Laem Chabang|TH|13.08|100.89;Tanjung Priok|ID|-6.10|106.88;Yokohama|JP|35.42|139.68;Vancouver|CA|49.29|-123.10;Durban|ZA|-29.88|31.02;Ras Tanura|SA|26.64|50.16;Fujairah|AE|25.18|56.36;Novorossiysk|RU|44.72|37.80;Port Hedland|AU|-20.31|118.58"""
STRAITS = """Strait of Hormuz|26.57|56.25;Strait of Malacca|2.50|101.60;Suez Canal|30.60|32.33;Bab el-Mandeb|12.58|43.33;Panama Canal|9.10|-79.70;Bosporus|41.12|29.07;Dardanelles|40.20|26.40;Danish Straits|55.80|10.80;Strait of Gibraltar|35.95|-5.60;Strait of Dover|51.00|1.45;Cape of Good Hope|-34.90|18.30;Taiwan Strait|24.50|119.50;Lombok Strait|-8.75|115.75;Bering Strait|65.80|-169.00"""

def ask(q):
    r = urllib.request.Request("https://query.wikidata.org/sparql", urllib.parse.urlencode({"query": q}).encode(), {"Accept": "application/sparql-results+json", "User-Agent": "NeatCraft-build/1.0"})
    return json.load(urllib.request.urlopen(r, timeout=90))["results"]["bindings"]

rows = []
for kind, q in QUERIES.items():
    for b in ask(q):
        g = lambda k: b.get(k, {}).get("value", "")
        name, st = g("xLabel"), g("st")
        m = re.match(r"Point\(([-\d.]+) ([-\d.]+)\)", g("at"))
        if not m or re.fullmatch(r"Q\d+", name):
            continue
        cap = float(g("cap") or 0)
        note = ""
        if kind == "nuclear":
            if any(w in st for w in ("decommission", "cancel", "propos", "project", "postpon")) or g("ret"):
                continue
            if "construction" in st:
                note = "Under construction"
            elif not st:
                if not g("start") or cap <= 0:
                    continue
                note = "Status not recorded"
        if kind == "hydro" and any(w in st for w in ("propos", "cancel", "postpon")):
            continue
        if kind == "hydro" and "construction" in st:
            note = "Under construction"
        if name in ("USS Sturgis", "SpaceX Starbase, Louisiana"):  # scrapped, and only planned
            continue
        if kind == "space" and not any(s in name for s in SPACE):
            continue
        if kind == "naval" and (int(g("wikis")) < 4 or any(s in name for s in CLOSED_BASES)):
            continue
        rows.append((kind, name, g("land"), f"{float(m[2]):.4f}", f"{float(m[1]):.4f}", str(round(cap)) if 0 < cap < 30000 else "", note, g("x").rsplit("/", 1)[1]))
for p in PORTS.split(";"):
    n, c, la, lo = p.split("|"); rows.append(("port", "Port of " + n, c, la, lo, "", "", ""))
for p in STRAITS.split(";"):
    n, la, lo = p.split("|"); rows.append(("strait", n, "", la, lo, "", "", ""))
rows.sort()
with open("sites.tsv", "w", encoding="utf-8") as f:
    f.writelines("\t".join(r) + "\n" for r in rows)
print(len(rows))
