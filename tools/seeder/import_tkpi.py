"""Merges the official Kemenkes RI TKPI (Tabel Komposisi Pangan Indonesia / Panganku.org)
dataset from `intanypurbasari/food-nutrition` (MIT License) into `seed/food_items.csv`.

Preserves all existing core food rows (names, `yolo_label` mappings, and verified tags used by
menu templates and Quick Food Scan) and appends 1,100+ real Indonesian foods with calibrated
default portions and evidence-based Medical Guard tags derived from TKPI nutrients.
"""

from __future__ import annotations

import csv
import io
import urllib.request
from pathlib import Path

TKPI_URL = (
    "https://raw.githubusercontent.com/intanypurbasari/food-nutrition/main/"
    "data_clean/tkpi_clean.csv"
)
FOOD_CSV = Path("seed/food_items.csv")

VALID_TAGS = {
    "spicy",
    "acidic",
    "fried",
    "high_sodium",
    "high_sugar",
    "refined_carb",
    "high_saturated_fat",
    "high_purine",
    "contains_peanut",
    "contains_seafood",
    "contains_egg",
    "contains_milk",
}


def parse_f(val: str | None, default: float = 0.0) -> float:
    try:
        v = float(val or "")
        return v if v >= 0.0 else default
    except Exception:
        return default


def default_portion(cat: str, name: str) -> int:
    c = (cat or "").lower()
    n = (name or "").lower()
    if any(
        w in n
        for w in [
            "sambal",
            "kecap",
            "saus",
            "minyak",
            "mentega",
            "margarin",
            "gula",
            "garam",
            "terasi",
            "bumbu",
        ]
    ):
        return 15
    if any(w in n for w in ["kerupuk", "keripik", "emping", "kacang"]):
        return 25
    if (
        any(
            w in n
            for w in [
                "es ",
                "teh",
                "kopi",
                "jus",
                "susu",
                "sirup",
                "minuman",
                "wedang",
                "air ",
            ]
        )
        or "minuman" in c
    ):
        return 250
    if any(
        w in n
        for w in [
            "bubur",
            "soto",
            "sop",
            "sup",
            "rawon",
            "sayur asem",
            "sayur lodeh",
            "sayur bayam",
            "gulai",
            "bakso",
            "mie ",
            "mi ",
        ]
    ):
        return 200
    if any(w in n for w in ["nasi", "lontong", "ketupat"]) or "serealia" in c:
        return 150
    if any(w in c for w in ["daging", "unggas", "ikan", "telur"]):
        return 80
    if any(w in c for w in ["sayur", "buah"]):
        return 100
    if any(w in c for w in ["kacang", "biji"]):
        return 50
    if any(w in c for w in ["lemak", "minyak", "bumbu"]):
        return 15
    return 100


def infer_tags(
    name: str,
    cat: str,
    sodium_mg: float,
    sugar_g: float,
    sat_fat_g: float,
    fat_g: float,
) -> list[str]:
    n = name.lower()
    c = (cat or "").lower()
    tags: list[str] = []

    def add(t: str) -> None:
        if t in VALID_TAGS and t not in tags:
            tags.append(t)

    # Numeric clinical thresholds from official TKPI nutrients (per 100g)
    if sodium_mg >= 400.0 or any(
        w in n
        for w in [
            "ikan asin",
            "telur asin",
            "kecap",
            "terasi",
            "asin",
            "bakso",
            "soto",
            "mie instan",
            "kornet",
            "sosis",
            "dendeng",
            "abon",
            "kerupuk",
        ]
    ):
        add("high_sodium")
    if sugar_g >= 15.0 or any(
        w in n
        for w in [
            "gula",
            "sirup",
            "madu",
            "selai",
            "dodol",
            "jenang",
            "manisan",
            "kental manis",
            "es teh manis",
            "boba",
            "permen",
            "cokelat manis",
            "kolak",
        ]
    ):
        add("high_sugar")
    if sat_fat_g >= 5.0 or fat_g >= 20.0 or any(
        w in n
        for w in [
            "santan",
            "rendang",
            "gulai",
            "gule",
            "opor",
            "lodeh",
            "lemak",
            "gajih",
            "kulit",
            "mentega",
            "margarin",
            "keju",
            "kornet",
        ]
    ):
        add("high_saturated_fat")

    # Preparation & culinary triggers
    if any(
        w in n
        for w in [
            "goreng",
            "keripik",
            "kerupuk",
            "peyek",
            "rempeyek",
            "bakwan",
            "geprek",
            "penyet",
            "kremes",
            "crispy",
            "katsu",
        ]
    ):
        add("fried")
    if any(
        w in n
        for w in [
            "sambal",
            "cabai",
            "cabe",
            "balado",
            "rica",
            "geprek",
            "penyet",
            "seblak",
            "pedas",
            "mercon",
            "rendang",
            "kalio",
        ]
    ):
        add("spicy")
    if any(
        w in n
        for w in [
            "asem",
            "asam",
            "jeruk",
            "lemon",
            "nanas",
            "cuka",
            "acar",
            "mangga muda",
            "belimbing",
            "kopi",
            "tomat",
            "markisa",
            "kedondong",
        ]
    ):
        add("acidic")
    if any(
        w in n
        for w in [
            "hati",
            "ampela",
            "usus",
            "babat",
            "paru",
            "limpa",
            "otak",
            "ginjal",
            "jeroan",
            "cumi",
            "udang",
            "kerang",
            "kepiting",
            "rajungan",
            "sarden",
            "teri",
            "emping",
            "melinjo",
            "kaldu",
        ]
    ):
        add("high_purine")
    if any(
        w in n
        for w in [
            "nasi putih",
            "nasi uduk",
            "nasi kuning",
            "nasi goreng",
            "bubur nasi",
            "lontong",
            "ketupat",
            "mie",
            "bihun",
            "kwetiau",
            "roti putih",
            "roti tawar",
            "tepung terigu",
            "makaroni",
            "spageti",
        ]
    ):
        add("refined_carb")

    # Allergens
    if any(
        w in n
        for w in [
            "kacang tanah",
            "pecel",
            "gado-gado",
            "gado gado",
            "ketoprak",
            "sate",
            "siomay",
            "batagor",
            "selai kacang",
            "bumbu kacang",
            "rempeyek kacang",
        ]
    ):
        add("contains_peanut")
    if "ikan" in c or any(
        w in n
        for w in [
            "ikan",
            "udang",
            "cumi",
            "kerang",
            "kepiting",
            "rajungan",
            "tongkol",
            "tuna",
            "cakalang",
            "salmon",
            "lele",
            "nila",
            "gurame",
            "bandeng",
            "teri",
            "pindang",
            "pempek",
            "otak-otak",
            "ebi",
            "terasi",
            "mujair",
            "patin",
            "kembung",
            "tenggiri",
            "kakap",
            "belut",
        ]
    ):
        add("contains_seafood")
    if "telur" in c or any(
        w in n for w in ["telur", "dadar", "ceplok", "orak-arik", "martabak telur"]
    ):
        add("contains_egg")
    if "susu" in c or any(
        w in n
        for w in [
            "susu",
            "keju",
            "yogurt",
            "yoghurt",
            "mentega",
            "es krim",
            "krimer",
            "whey",
        ]
    ):
        add("contains_milk")

    return tags


def main() -> None:
    with FOOD_CSV.open("r", encoding="utf-8-sig", newline="") as f:
        existing_rows = list(csv.DictReader(f))

    existing_names = {r["name"].strip().lower() for r in existing_rows}

    req = urllib.request.Request(TKPI_URL, headers={"User-Agent": "asupin-seeder/1.0"})
    raw = urllib.request.urlopen(req, timeout=30).read().decode("utf-8-sig")
    tkpi_rows = list(csv.DictReader(io.StringIO(raw)))

    out_rows: list[dict[str, str]] = []
    for r in existing_rows:
        out_rows.append(
            {
                "name": r["name"].strip(),
                "tkpi_code": (r.get("tkpi_code") or "").strip(),
                "yolo_label": (r.get("yolo_label") or "").strip(),
                "default_portion_g": r["default_portion_g"].strip(),
                "kcal_per_100g": r["kcal_per_100g"].strip(),
                "protein_per_100g": r["protein_per_100g"].strip(),
                "carbs_per_100g": r["carbs_per_100g"].strip(),
                "fat_per_100g": r["fat_per_100g"].strip(),
                "tags": (r.get("tags") or "").strip(),
            }
        )

    added = 0
    skipped = 0
    for r in tkpi_rows:
        name = (r.get("food_name_original") or "").strip()
        if not name or len(name) > 120:
            skipped += 1
            continue
        low = name.lower()
        if low in existing_names:
            continue
        kcal = parse_f(r.get("energy_kcal"), -1.0)
        prot = parse_f(r.get("protein_g"), 0.0)
        carb = parse_f(r.get("carbohydrate_g"), 0.0)
        fat = parse_f(r.get("fat_g"), 0.0)
        if kcal < 0.0 or kcal > 950.0:
            skipped += 1
            continue

        na = parse_f(r.get("sodium_mg"), 0.0)
        sugar = parse_f(r.get("sugars_total_g"), 0.0)
        sat = parse_f(r.get("saturated_fat_g"), 0.0)
        cat = r.get("category_original") or ""
        portion = default_portion(cat, name)
        tags = infer_tags(name, cat, na, sugar, sat, fat)
        tkpi_code = (r.get("food_id") or "").strip().upper()

        existing_names.add(low)
        out_rows.append(
            {
                "name": name,
                "tkpi_code": tkpi_code,
                "yolo_label": "",
                "default_portion_g": str(portion),
                "kcal_per_100g": f"{kcal:.1f}",
                "protein_per_100g": f"{prot:.1f}",
                "carbs_per_100g": f"{carb:.1f}",
                "fat_per_100g": f"{fat:.1f}",
                "tags": ";".join(tags),
            }
        )
        added += 1

    fieldnames = [
        "name",
        "tkpi_code",
        "yolo_label",
        "default_portion_g",
        "kcal_per_100g",
        "protein_per_100g",
        "carbs_per_100g",
        "fat_per_100g",
        "tags",
    ]
    with FOOD_CSV.open("w", encoding="utf-8", newline="") as f:
        writer = csv.DictWriter(f, fieldnames=fieldnames)
        writer.writeheader()
        writer.writerows(out_rows)

    print(
        f"TOTAL_FOOD_ITEMS: {len(out_rows)} "
        f"(existing={len(existing_rows)}, tkpi_added={added}, skipped={skipped})"
    )


if __name__ == "__main__":
    main()
