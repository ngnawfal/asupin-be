"""Caches the SigLIP2 crop embeddings of labelled photos so vocabulary and scoring experiments
run offline in numpy (no model needed). Usage:
  DETECTOR_MODELS_DIR=models python dump_image_embeddings.py PHOTOS_DIR OUT.npz [--per-class 6]
"""
import argparse, collections, json
from pathlib import Path

import numpy as np
from PIL import Image

import server
from evaluate import CLASS_KEYWORDS, INGREDIENT_KEYWORDS, norm

p = argparse.ArgumentParser()
p.add_argument("folder", type=Path)
p.add_argument("out", type=Path)
p.add_argument("--per-class", type=int, default=6)
p.add_argument("--set", choices=["dishes", "ingredients"], default="dishes")
a = p.parse_args()
KEYS = INGREDIENT_KEYWORDS if a.set == "ingredients" else CLASS_KEYWORDS
server._load_model()
meta = json.loads((a.folder / "meta.json").read_text(encoding="utf-8"))
used = collections.Counter()
embs, classes, files = [], [], []
for m in meta:
    cls = norm(m["label"])
    if cls not in KEYS or used[cls] >= a.per_class:
        continue
    used[cls] += 1
    rgb = Image.open(a.folder / Path(m["file"]).name).convert("RGB")
    batch, _ = server._make_crops(rgb)
    out = server._sess.run(["pooler_output"], {"pixel_values": batch})[0]
    e = out / np.clip(np.linalg.norm(out, axis=-1, keepdims=True), 1e-8, None)
    embs.append(e.astype(np.float32)); classes.append(cls); files.append(m["file"])
np.savez(a.out, embs=np.stack(embs), classes=np.array(classes), files=np.array(files))
print(len(classes), "photos ->", a.out)
