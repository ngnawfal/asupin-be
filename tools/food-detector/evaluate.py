"""Measures scan accuracy on labelled photos.

Photos: a folder with `meta.json` = [{"file": "...jpg", "label": "<class name>"}] (for example the
`rzyuanda/indonesian_food_v2` test split from Hugging Face). A prediction counts as correct when
its label contains one of the keywords listed for that class in `CLASS_KEYWORDS`.

  DETECTOR_MODELS_DIR=models python evaluate.py /path/to/photos [--top 3]

Reports top-1 (primary dish) and top-N (primary dish + its alternatives), per class, plus the most
common confusions, so the weak prompts can be fixed.
"""

from __future__ import annotations

import argparse
import collections
import json
from pathlib import Path

from PIL import Image

# class (lowercase, as in the dataset) -> label substrings that count as correct.
CLASS_KEYWORDS: dict[str, list[str]] = {
    "rendang": ["rendang"],
    "rendang daging sapi": ["rendang"],
    "kerak telor": ["kerak_telor"],
    "onde-onde": ["onde"],
    "rujak buah": ["rujak"],
    "kue pukis": ["pukis"],
    "bakso": ["bakso", "baso"],
    "rawon": ["rawon"],
    "nasi uduk": ["nasi_uduk", "uduk"],
    "telur balado": ["telur_balado", "balado"],
    "pisang molen": ["molen", "pisang_goreng"],
    "sate padang": ["sate_padang", "sate"],
    "lontong sayur": ["lontong_sayur", "lontong"],
    "soto makasar": ["coto", "soto"],
    "telur gulung": ["telur_gulung"],
    "nasi liwet": ["nasi_liwet", "liwet"],
    "nasi padang": ["nasi_padang", "padang", "rendang"],
    "nasi goreng": ["nasi_goreng"],
    "soto": ["soto"],
    "martabak manis": ["martabak_manis"],
    "pecel lele": ["pecel_lele", "lele"],
    "mie ayam": ["mie_ayam"],
    "mie goreng": ["mie_goreng", "mie_instan"],
    "martabak telur": ["martabak_telur", "martabak"],
    "ketoprak": ["ketoprak", "gado"],
    "sayur asem": ["sayur_asem", "asem"],
    "soto ayam": ["soto"],
    "soto udang": ["soto"],
}

# Ingredient photos (SunnyAgarwal4274/Food_and_Vegetables, 36 classes; classes we have no label for are left out).
INGREDIENT_KEYWORDS: dict[str, list[str]] = {
    "apple": ["apel"],
    "banana": ["pisang"],
    "beetroot": ["bit"],
    "bell pepper": ["paprika"],
    "capsicum": ["paprika"],
    "paprika": ["paprika"],
    "cabbage": ["kol"],
    "carrot": ["wortel"],
    "cauliflower": ["kembang_kol"],
    "chilli pepper": ["cabai"],
    "jalepeno": ["cabai"],
    "corn": ["jagung"],
    "sweetcorn": ["jagung"],
    "cucumber": ["timun"],
    "eggplant": ["terong"],
    "garlic": ["bawang_putih"],
    "ginger": ["jahe"],
    "lemon": ["lemon", "jeruk_nipis"],
    "lettuce": ["selada"],
    "mango": ["mangga"],
    "onion": ["bawang"],
    "orange": ["jeruk"],
    "peas": ["kapri", "kacang"],
    "pineapple": ["nanas"],
    "potato": ["kentang"],
    "raddish": ["lobak"],
    "turnip": ["lobak"],
    "soy beans": ["kedelai"],
    "spinach": ["bayam"],
    "sweetpotato": ["ubi"],
    "tomato": ["tomat"],
    "watermelon": ["semangka"],
}

ALIASES = {
    "telor gulung": "telur gulung",
    "martabak elur": "martabak telur",
    "masi padang": "nasi padang",
    "pisang goreng": "pisang molen",
}


def norm(name: str) -> str:
    key = " ".join(name.lower().split())
    return ALIASES.get(key, key)


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("folder", type=Path)
    parser.add_argument("--top", type=int, default=3)
    parser.add_argument("--set", choices=["dishes", "ingredients"], default="dishes")
    parser.add_argument("--min-class", type=int, default=3, help="skip classes with fewer photos")
    parser.add_argument("--per-class", type=int, default=0, help="use at most N photos per class (0 = all)")
    args = parser.parse_args()

    import server  # loads the model named by DETECTOR_MODELS_DIR

    server._load_model()
    meta = json.loads((args.folder / "meta.json").read_text(encoding="utf-8"))
    per_class: dict[str, list[tuple[bool, bool, str]]] = collections.defaultdict(list)
    confusions: collections.Counter = collections.Counter()
    no_detection = 0
    used: collections.Counter = collections.Counter()
    for m in meta:
        cls = norm(m["label"])
        keys = (INGREDIENT_KEYWORDS if args.set == "ingredients" else CLASS_KEYWORDS).get(cls)
        if not keys or (args.per_class and used[cls] >= args.per_class):
            continue
        used[cls] += 1
        dets = server.detect_image(Image.open(args.folder / Path(m["file"]).name))
        foods = [d for d in dets if d["label"] != "plate"]
        if not foods:
            no_detection += 1
            per_class[cls].append((False, False, "(tidak terdeteksi)"))
            continue
        primary = foods[0]
        top1 = any(k in primary["label"] for k in keys)
        labels = [primary["label"]] + [a["label"] for a in primary["alternatives"][: args.top - 1]]
        topn = any(k in l for l in labels for k in keys)
        per_class[cls].append((top1, topn, primary["label"]))
        if not top1:
            confusions[(cls, primary["label"])] += 1

    total = [r for rows in per_class.values() for r in rows]
    kept = {c: r for c, r in per_class.items() if len(r) >= args.min_class}
    print(f"{'kelas':<22}{'foto':>5}{'top-1':>8}{'top-' + str(args.top):>8}")
    for cls, rows in sorted(kept.items(), key=lambda kv: -len(kv[1])):
        n = len(rows)
        print(f"{cls:<22}{n:>5}{sum(r[0] for r in rows) / n:>8.0%}{sum(r[1] for r in rows) / n:>8.0%}")
    n = len(total)
    print(f"\nSEMUA: {n} foto | top-1 {sum(r[0] for r in total) / n:.1%} | top-{args.top} {sum(r[1] for r in total) / n:.1%} | tanpa deteksi {no_detection}")
    print("\nTertukar paling sering:")
    for (cls, got), c in confusions.most_common(12):
        print(f"  {cls} -> {got}  x{c}")


if __name__ == "__main__":
    main()
