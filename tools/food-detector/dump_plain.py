"""Caches SigLIP2 crop embeddings for every image in a folder (no labels), e.g. NON-food photos used to check
that a scoring change does not make landscapes or people look like food.
  DETECTOR_MODELS_DIR=models python dump_plain.py FOLDER OUT.npz
"""
import sys
from pathlib import Path

import numpy as np
from PIL import Image

import server

folder, out = Path(sys.argv[1]), Path(sys.argv[2])
server._load_model()
files = sorted(p for p in folder.iterdir() if p.suffix.lower() in {".jpg", ".jpeg", ".png", ".webp"})
embs = []
for f in files:
    batch, _ = server._make_crops(Image.open(f).convert("RGB"))
    o = server._sess.run(["pooler_output"], {"pixel_values": batch})[0]
    embs.append((o / np.clip(np.linalg.norm(o, axis=-1, keepdims=True), 1e-8, None)).astype(np.float32))
np.savez(out, embs=np.stack(embs), files=np.array([f.name for f in files]))
print(len(files), "images ->", out)
