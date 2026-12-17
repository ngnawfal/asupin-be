"""Builds the complete scan vocabulary and its embeddings.

Four tiers feed the SigLIP2 zero-shot matcher, each one a label -> prompts entry plus a
`food_items` row (the label is `food_items.yolo_label`):

1. `labels.py`          hand-written prompts for the first 43 foods (already in food_items.csv)
2. `dish_prompts.py`    curated plated dishes; their rows live in `seed/scan_dishes.csv`
3. Well-known TKPI dishes  mie ayam, rawon, gado-gado, ketoprak, gudeg, pempek ... from
                        `seed/food_items.csv` (see FAMOUS) get a label and a prompt made from their
                        name. Measured on 173 Hugging Face photos, adding the ~260 other TKPI
                        dishes (mostly obscure regional ones) LOWERED accuracy (30% -> 28% top-1)
                        and made a junk entry win 9% of photos, so they are not scannable; they
                        stay searchable for corrections (`GET /foods/search`).
4. `ingredient_prompts.py`  ~150 common ingredients and small items (pakcoy, wortel, tempe mentah,
                        buah, ikan, kacang ...). Each maps to an EXISTING TKPI row by exact name, so
                        their nutrition is the official TKPI value and no new data is needed.

Outputs (re-runnable, deterministic):
  models/text_embeddings.npz   food_labels / food_embs / neg_embs / groups / bias for server.py
  ../../seed/tkpi_dish_labels.csv   `name,yolo_label` so the seeder can attach tier-3 labels

Usage (from tools/food-detector, with the SigLIP2 text model in models/):
  python build_vocab.py
"""

from __future__ import annotations

import argparse
import csv
import re
import unicodedata
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parents[2]
SEED = ROOT / "seed"

# Not shown to users: not appropriate for this app (non-halal or non-food of concern) or not a
# photographable plated dish.
BLOCKED = re.compile(
    r"anjing|\brw\b|tikus|kuda|biawak|ular\b|kelelawar|monyet|katak|penyu|babi|"
    r"mentah|\braw\b|segar|bubuk|tepung|minyak|sirup|essence|ekstrak|\bgaram\b|kecap|saus|"
    r"terasi|bumbu|santan|\bair\b|biji|\bdaun\b|kulit|cap beruang|\bcake\b",
    re.I,
)
# TKPI dishes people actually photograph (matched against the TKPI name, lowercase).
FAMOUS = re.compile(
    r"^(mie ayam|mie bakso|ketoprak|gado-gado|rawon|gudeg|lontong|bubur nasi|bubur sagu|nasi rames|"
    r"nasi gurih|rujak cingur|rujak aceh|martabak (india|mesir)|tekwan|pempek (telur|kapal selam|"
    r"adaan|kelesan)|sayur asem|pisang goreng|onde-onde|es krim|kue lumpur|kue putu)\b",
    re.I,
)

MAX_LEN = 64
# Added to an ingredient label's score. Measured on 173 dish photos + 192 vegetable/fruit photos:
# without it ingredients win 14% of dish photos; -0.02 restores dish top-5 (53% -> 59%) while
# ingredients stay at 89% top-5 (92% without).
INGREDIENT_BIAS = -0.02


def slug(name: str) -> str:
    text = unicodedata.normalize("NFKD", name).encode("ascii", "ignore").decode().lower()
    text = re.sub(r"\([^)]*\)", " ", text)
    text = re.sub(r"[^a-z0-9]+", "_", text).strip("_")
    return text[:48] or "makanan"


def clean_name(name: str) -> str:
    text = re.sub(r"\([^)]*\)", " ", name)
    text = re.sub(r",?\s*masakan\b", "", text, flags=re.I)
    return re.sub(r"\s+", " ", text.replace(",", " ")).strip()


def tkpi_dishes(taken_labels: set[str], taken_names: set[str]) -> list[tuple[str, str, list[str]]]:
    """(name, label, prompts) for TKPI plated dishes without a label yet."""
    out: list[tuple[str, str, list[str]]] = []
    seen = set(taken_labels)
    with (SEED / "food_items.csv").open(encoding="utf-8", newline="") as f:
        for row in csv.DictReader(f):
            name = row["name"].strip()
            if row["yolo_label"] or name.lower() in taken_names:
                continue
            if BLOCKED.search(name) or not FAMOUS.search(name):
                continue
            label = "tkpi_" + slug(name)
            if label in seen:
                continue
            seen.add(label)
            nice = clean_name(name)
            out.append(
                (
                    name,
                    label,
                    [
                        f"a photo of Indonesian food {nice}",
                        f"a plate of {nice}, a traditional Indonesian dish or snack",
                    ],
                )
            )
    return out


def encode_texts(tokenizer, sess, texts: list[str]) -> np.ndarray:
    eos_id = tokenizer.token_to_id("<eos>") or 1
    pad_id = tokenizer.token_to_id("<pad>") or 0
    ids_batch = np.full((len(texts), MAX_LEN), pad_id, dtype=np.int64)
    for i, text in enumerate(texts):
        ids = tokenizer.encode(text.lower(), add_special_tokens=False).ids
        ids = ids[: MAX_LEN - 1] + [eos_id]
        ids_batch[i, : len(ids)] = ids
    out = sess.run(["pooler_output"], {"input_ids": ids_batch})[0]
    norms = np.linalg.norm(out, axis=-1, keepdims=True)
    return (out / np.clip(norms, 1e-8, None)).astype(np.float32)


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--models-dir", type=Path, default=Path("models"))
    parser.add_argument("--out", type=Path, default=Path("models/text_embeddings.npz"))
    parser.add_argument("--no-tkpi", action="store_true", help="only tiers 1 and 2")
    args = parser.parse_args()

    import onnxruntime as ort
    from tokenizers import Tokenizer

    from labels import FOOD_PROMPTS, NEGATIVE_PROMPTS

    prompts: dict[str, list[str]] = dict(FOOD_PROMPTS)
    groups: dict[str, str] = {}
    overrides: dict[str, list[str]] = {}
    priors: dict[str, float] = {}
    try:
        from dish_prompts import DISH_GROUPS, DISH_PROMPTS, LABEL_PRIOR, PROMPT_OVERRIDES

        overrides.update(PROMPT_OVERRIDES)
        priors.update(LABEL_PRIOR)
        clash = set(DISH_PROMPTS) & set(prompts)
        if clash:
            raise SystemExit(f"labels in both labels.py and dish_prompts.py: {sorted(clash)}")
        prompts.update(DISH_PROMPTS)
        groups.update(DISH_GROUPS)
    except ModuleNotFoundError:
        print("dish_prompts.py not found: skipping the curated tier")

    names_taken: set[str] = set()
    for csv_name in ("food_items.csv", "scan_dishes.csv"):
        path = SEED / csv_name
        if path.exists():
            with path.open(encoding="utf-8", newline="") as f:
                names_taken |= {r["name"].strip().lower() for r in csv.DictReader(f) if r.get("yolo_label")}

    tkpi: list[tuple[str, str, list[str]]] = []
    ingredient_labels: set[str] = set()
    if not args.no_tkpi:
        tkpi = tkpi_dishes(set(prompts), names_taken)
        for _, label, p in tkpi:
            prompts[label] = p
        try:
            from ingredient_prompts import INGREDIENTS

            clash = set(INGREDIENTS) & set(prompts)
            if clash:
                raise SystemExit(f"ingredient labels already used: {sorted(clash)}")
            for label, spec in INGREDIENTS.items():
                prompts[label] = spec["prompts"]
                groups[label] = spec["group"]
                tkpi.append((spec["tkpi"], label, spec["prompts"]))
                ingredient_labels.add(label)
        except ModuleNotFoundError:
            print("ingredient_prompts.py not found: skipping the ingredient tier")
        with (SEED / "tkpi_dish_labels.csv").open("w", encoding="utf-8", newline="") as f:
            w = csv.writer(f, lineterminator="\n")
            w.writerow(["name", "yolo_label"])
            for name, label, _ in tkpi:
                w.writerow([name, label])

    for label, p in overrides.items():
        if label not in prompts:
            raise SystemExit(f"PROMPT_OVERRIDES names an unknown label: {label}")
        prompts[label] = p
    unknown = sorted(set(priors) - set(prompts))
    if unknown:
        raise SystemExit(f"LABEL_PRIOR names unknown labels: {unknown}")

    tokenizer = Tokenizer.from_file(str(args.models_dir / "tokenizer.json"))
    sess = ort.InferenceSession(
        str(args.models_dir / "text_model_quantized.onnx"), providers=["CPUExecutionProvider"]
    )
    labels = list(prompts)
    embs = []
    for label in labels:
        e = encode_texts(tokenizer, sess, prompts[label])
        mean = e.mean(axis=0)
        embs.append((mean / max(float(np.linalg.norm(mean)), 1e-8)).astype(np.float32))
    neg = encode_texts(tokenizer, sess, NEGATIVE_PROMPTS)
    group_names = np.array([groups.get(l, "") for l in labels])
    bias = np.array(
        [(INGREDIENT_BIAS if l in ingredient_labels else 0.0) + priors.get(l, 0.0) for l in labels],
        dtype=np.float32,
    )
    np.savez(
        args.out,
        food_labels=np.array(labels),
        food_embs=np.stack(embs),
        neg_embs=neg,
        groups=group_names,
        bias=bias,
    )
    print(
        f"{len(labels)} labels ({len(FOOD_PROMPTS)} base + {len(labels) - len(FOOD_PROMPTS) - len(tkpi)} curated"
        f" + {len(tkpi)} TKPI dishes and ingredients) -> {args.out}"
    )


if __name__ == "__main__":
    main()
