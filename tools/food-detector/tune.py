"""Offline scoring experiments on cached crop embeddings (no model needed).

Photos are embedded once with `dump_image_embeddings.py`; this script replays the sidecar's primary-dish
scoring in numpy so label calibration can be tuned and measured in seconds.

  python tune.py dump.npz text_embeddings.npz [--write tuned.npz --alpha 0.5 --side 0.02]

The sidecar already adds a per-label `bias` to every similarity, so a calibration found here ships as a new
`bias` array inside text_embeddings.npz: no code change in server.py.

Calibration ("hubness" correction): a few labels (generic salads, mixed fried snacks) score moderately high on
almost every plate and steal the top spot from the right dish. For each label we measure its mean score on
photos where it is WRONG and subtract `alpha` times that mean. Reported numbers use leave-one-class-out: the
mean used for a class never includes that class's own photos.
"""

from __future__ import annotations

import argparse
import collections
from pathlib import Path

import numpy as np

from evaluate import CLASS_KEYWORDS

# Condiments and sides that should rarely be the primary dish of a photo (mirrors server.SMALL_SIDE_LABELS).
SIDE_LABELS = {
    "sambal_terasi", "sambal_bawang", "sambal_pecel", "kerupuk", "kacang_tanah", "acar_timun",
}


def is_correct(label: str, cls: str) -> bool:
    return any(k in label for k in CLASS_KEYWORDS[cls])


def load(dump_path: Path, text_path: Path):
    d = np.load(dump_path, allow_pickle=False)
    t = np.load(text_path, allow_pickle=False)
    labels = [str(x) for x in t["food_labels"].tolist()]
    return {
        "embs": d["embs"].astype(np.float32),  # [N, crops, D]
        "classes": [str(c) for c in d["classes"].tolist()],
        "files": [str(f) for f in d["files"].tolist()],
        "labels": labels,
        "food_embs": t["food_embs"].astype(np.float32),
        "bias": t["bias"].astype(np.float32),
        "text": t,
    }


def global_scores(data, bias: np.ndarray) -> np.ndarray:
    """Sidecar rule: primary dish from 0.55*full + 0.45*center similarity (+ per-label bias)."""
    sims = data["embs"] @ data["food_embs"].T + bias  # [N, crops, L]
    return 0.55 * sims[:, 0] + 0.45 * sims[:, 1]


def impostor_mean(data, g: np.ndarray, skip_class: str | None) -> np.ndarray:
    labels, classes = data["labels"], data["classes"]
    n, n_labels = g.shape
    mean = np.zeros(n_labels, np.float32)
    for i, label in enumerate(labels):
        keep = [
            p for p in range(n)
            if classes[p] != skip_class and not is_correct(label, classes[p])
        ]
        if keep:
            mean[i] = g[keep, i].mean()
    return mean


def abstain_rate(data, bias: np.ndarray, min_sim: float = 0.065, neg_margin: float = -0.003) -> float:
    """Share of photos the sidecar would answer with an empty list (mirrors server.detect_image's gates)."""
    sims = data["embs"] @ data["food_embs"].T + bias
    neg = data["embs"][:, 0] @ data["text"]["neg_embs"].astype(np.float32).T  # full crop vs negatives
    empty = 0
    for p in range(sims.shape[0]):
        glob = 0.55 * sims[p, 0] + 0.45 * sims[p, 1]
        i = int(np.argmax(glob))
        primary = float(max(sims[p, 0, i], sims[p, 1, i]))
        if primary < min_sim or float(neg[p].max()) > primary - neg_margin:
            empty += 1
    return empty / sims.shape[0]


def ranks(g_row: np.ndarray, labels: list[str], cls: str) -> int:
    """1-based rank of the first correct label (large number when none in the top 40)."""
    order = np.argsort(-g_row)[:40]
    for r, idx in enumerate(order, start=1):
        if is_correct(labels[int(idx)], cls):
            return r
    return 99


def evaluate(data, g: np.ndarray):
    labels, classes = data["labels"], data["classes"]
    per = collections.defaultdict(list)
    for p, cls in enumerate(classes):
        per[cls].append(ranks(g[p], labels, cls))
    n = sum(len(v) for v in per.values())
    t1 = sum(r == 1 for v in per.values() for r in v) / n
    t3 = sum(r <= 3 for v in per.values() for r in v) / n
    t5 = sum(r <= 5 for v in per.values() for r in v) / n
    macro1 = float(np.mean([np.mean([r == 1 for r in v]) for v in per.values()]))
    return {"n": n, "top1": t1, "top3": t3, "top5": t5, "macro_top1": macro1, "per": per}


def loco_scores(data, alpha: float, side: float) -> np.ndarray:
    """Calibrated scores where each photo's class was held out of the calibration."""
    base = global_scores(data, data["bias"])
    classes = data["classes"]
    out = np.empty_like(base)
    cache: dict[str, np.ndarray] = {}
    side_vec = np.array([-side if lb in SIDE_LABELS else 0.0 for lb in data["labels"]], np.float32)
    for p, cls in enumerate(classes):
        if cls not in cache:
            cache[cls] = impostor_mean(data, base, cls)
        out[p] = base[p] - alpha * (cache[cls] - cache[cls].mean()) + side_vec
    return out


def show(name: str, res: dict) -> None:
    print(f"{name:<38} top1 {res['top1']*100:5.1f}%  top3 {res['top3']*100:5.1f}%  top5 {res['top5']*100:5.1f}%"
          f"  macro-top1 {res['macro_top1']*100:5.1f}%")


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("dump", type=Path)
    ap.add_argument("text", type=Path)
    ap.add_argument("--write", type=Path, help="write a text_embeddings.npz with the calibrated bias")
    ap.add_argument("--alpha", type=float, default=None)
    ap.add_argument("--side", type=float, default=None)
    ap.add_argument("--classes", nargs="*", default=["mie goreng", "mie ayam", "nasi goreng"])
    a = ap.parse_args()

    data = load(a.dump, a.text)
    print(f"{data['embs'].shape[0]} photos, {len(data['labels'])} labels, classes={len(set(data['classes']))}")
    base = evaluate(data, global_scores(data, data["bias"]))
    show("baseline (production)", base)

    best = None
    for alpha in (0.0, 0.25, 0.5, 0.75, 1.0, 1.5):
        for side in (0.0, 0.02, 0.04):
            res = evaluate(data, loco_scores(data, alpha, side))
            show(f"LOCO alpha={alpha} side={side}", res)
            key = (res["macro_top1"], res["top3"])
            if best is None or key > best[0]:
                best = (key, alpha, side, res)

    alpha = a.alpha if a.alpha is not None else best[1]
    side = a.side if a.side is not None else best[2]
    final = evaluate(data, loco_scores(data, alpha, side))
    print(f"\nchosen alpha={alpha} side={side}")
    g_all = global_scores(data, data["bias"])
    mean_all = impostor_mean(data, g_all, None)
    side_all = np.array([-side if lb in SIDE_LABELS else 0.0 for lb in data["labels"]], np.float32)
    cal_bias = (data["bias"] - alpha * (mean_all - mean_all.mean()) + side_all).astype(np.float32)
    print(f"empty answers (below thresholds): current bias {abstain_rate(data, data['bias'])*100:.1f}%"
          f"  ->  calibrated {abstain_rate(data, cal_bias)*100:.1f}%")
    show("baseline", base)
    show("chosen (LOCO)", final)
    print("\nper class (top1 rate, baseline -> chosen):")
    for cls in sorted(base["per"]):
        b = np.mean([r == 1 for r in base["per"][cls]])
        c = np.mean([r == 1 for r in final["per"][cls]])
        mark = "  <--" if cls in a.classes else ""
        print(f"  {cls:<22} {b*100:5.0f}% -> {c*100:5.0f}%  (n={len(base['per'][cls])}){mark}")

    if a.write:
        g = global_scores(data, data["bias"])
        mean = impostor_mean(data, g, None)
        side_vec = np.array([-side if lb in SIDE_LABELS else 0.0 for lb in data["labels"]], np.float32)
        # Centered: the average shift is zero, so absolute scores keep the scale the sidecar's thresholds
        # (MIN_FOOD_SIM, NEG_MARGIN ...) were tuned on. Only the "hub" labels move down relative to the rest.
        new_bias = (data["bias"] - alpha * (mean - mean.mean()) + side_vec).astype(np.float32)
        arrays = {k: data["text"][k] for k in data["text"].files}
        arrays["bias"] = new_bias
        np.savez(a.write, **arrays)
        print(f"wrote {a.write}  (bias range {new_bias.min():.3f}..{new_bias.max():.3f})")


if __name__ == "__main__":
    main()
