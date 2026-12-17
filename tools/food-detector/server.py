"""Lightweight SigLIP2 ONNX HTTP sidecar for Asupin Quick Food Scan (`DETECTOR=http`).

Implements the contract expected by `crates/vision/src/detector.rs`:
- `GET /health` -> 200 OK
- `POST /detect` (multipart field `image`) -> `[{"label": str, "confidence": float, "bbox": [x1,y1,x2,y2]}]`
"""

from __future__ import annotations

import io
import os
from pathlib import Path

import numpy as np
import onnxruntime as ort
from fastapi import FastAPI, File, HTTPException, UploadFile
from PIL import Image

MODELS_DIR = Path(os.environ.get("DETECTOR_MODELS_DIR", "models"))
VISION_MODEL_PATH = MODELS_DIR / "vision_model_quantized.onnx"
EMBEDDINGS_PATH = MODELS_DIR / "text_embeddings.npz"

# Calibrated SigLIP2 cosine similarity thresholds (tunable via env).
MIN_FOOD_SIM = float(os.environ.get("DETECTOR_MIN_FOOD_SIM", "0.065"))
MIN_SECONDARY_SIM = float(os.environ.get("DETECTOR_MIN_SECONDARY_SIM", "0.095"))
# A dish must beat the best "not food" prompt by at least this much. Slightly negative because the scoring
# calibration in text_embeddings.npz (see tune.py) lowers the score of generic "hub" labels; measured on 183
# food photos + 16 non-food photos this keeps empty answers on food and false detections on non-food equal to the
# previous setting (6.0% / 37.5%) while raising top-1 from 29.0% to 32.8%.
NEG_MARGIN = float(os.environ.get("DETECTOR_NEG_MARGIN", "-0.003"))
SECONDARY_MARGIN = float(os.environ.get("DETECTOR_SECONDARY_MARGIN", "0.028"))
SIBLING_MARGIN = float(os.environ.get("DETECTOR_SIBLING_MARGIN", "0.055"))
MAX_ITEMS = int(os.environ.get("DETECTOR_MAX_ITEMS", "4"))
THREADS = int(os.environ.get("DETECTOR_THREADS", "2"))

# Visually similar food groups (e.g. golden-brown fried textures). When one item from a group
# already wins the full image, another item from the same group needs a much stronger localized
# quadrant win before being added as a separate item — preventing single-dish photos (like fried
# chicken) from hallucinating fried fish / fried tempeh on overlapping crops.
VISUAL_GROUPS: dict[str, str] = {
    "ayam_goreng": "fried_brown",
    "ayam_bakar": "fried_brown",
    "ayam_geprek": "fried_brown",
    "ayam_rica_rica": "fried_brown",
    "ikan_lele_goreng": "fried_brown",
    "ikan_nila_goreng": "fried_brown",
    "udang_goreng": "fried_brown",
    "cumi_goreng": "fried_brown",
    "tempe_goreng": "fried_brown",
    "tempe_bacem": "fried_brown",
    "orek_tempe": "fried_brown",
    "tahu_goreng": "fried_brown",
    "perkedel": "fried_brown",
    "bakwan": "fried_brown",
    "pisang_goreng": "fried_brown",
    "hati_ayam": "fried_brown",
    "usus_ayam": "fried_brown",
    "semur_daging": "fried_brown",
    "telur_dadar": "egg",
    "telur_ceplok": "egg",
    "telur_balado": "egg",
    "telur_rebus": "egg",
    "sambal_terasi": "sambal",
    "sambal_bawang": "sambal",
    "sambal_pecel": "sambal",
    "terong_balado": "sambal",
    "tumis_kangkung": "veg_green",
    "tumis_buncis": "veg_green",
    "sayur_rebus": "veg_green",
    "bakso": "soup_noodle",
    "kuah_soto": "soup_noodle",
    "sayur_asem": "soup_noodle",
    "sayur_lodeh": "soup_noodle",
    "mie_instan": "noodle",
    "bihun_goreng": "noodle",
    "es_teh_manis": "drink",
    "teh_tawar": "drink",
    "jeruk_hangat": "drink",
}

SMALL_SIDE_LABELS = {
    "sambal_terasi",
    "sambal_bawang",
    "sambal_pecel",
    "kerupuk",
    "kacang_tanah",
}

app = FastAPI(title="Asupin Food Detector (SigLIP2 ONNX)")

_sess: ort.InferenceSession | None = None
_food_labels: list[str] = []
_food_embs: np.ndarray | None = None
_food_bias: np.ndarray | None = None  # per-label score offset (ingredients are nudged down, see build_vocab.py)
_neg_embs: np.ndarray | None = None


def _load_model() -> None:
    global _sess, _food_labels, _food_embs, _food_bias, _neg_embs
    if not VISION_MODEL_PATH.exists():
        raise RuntimeError(f"Vision model not found: {VISION_MODEL_PATH}")
    if not EMBEDDINGS_PATH.exists():
        raise RuntimeError(f"Embeddings file not found: {EMBEDDINGS_PATH}")

    opts = ort.SessionOptions()
    opts.intra_op_num_threads = THREADS
    opts.inter_op_num_threads = 1
    opts.graph_optimization_level = ort.GraphOptimizationLevel.ORT_ENABLE_ALL

    _sess = ort.InferenceSession(
        str(VISION_MODEL_PATH),
        sess_options=opts,
        providers=["CPUExecutionProvider"],
    )
    data = np.load(EMBEDDINGS_PATH, allow_pickle=False)
    _food_labels = [str(x) for x in data["food_labels"].tolist()]
    _food_embs = data["food_embs"].astype(np.float32)
    _neg_embs = data["neg_embs"].astype(np.float32)
    _food_bias = data["bias"].astype(np.float32) if "bias" in data else np.zeros(len(_food_labels), np.float32)
    if "groups" in data:
        # Visual-similarity groups of the curated dishes (see build_vocab.py).
        for label, group in zip(_food_labels, data["groups"].tolist()):
            if group:
                VISUAL_GROUPS.setdefault(label, str(group))


@app.on_event("startup")
def on_startup() -> None:
    _load_model()


def _preprocess_crop(img: Image.Image) -> np.ndarray:
    resized = img.resize((224, 224), Image.Resampling.BILINEAR)
    arr = np.asarray(resized, dtype=np.float32) / 255.0
    arr = (arr - 0.5) / 0.5
    return np.transpose(arr, (2, 0, 1))


def _make_crops(img: Image.Image) -> tuple[np.ndarray, list[tuple[str, list[float]]]]:
    w, h = img.size
    specs: list[tuple[str, tuple[int, int, int, int]]] = [
        ("full", (0, 0, w, h)),
        ("center", (int(w * 0.15), int(h * 0.15), int(w * 0.85), int(h * 0.85))),
        ("tl", (0, 0, int(w * 0.55), int(h * 0.55))),
        ("tr", (int(w * 0.45), 0, w, int(h * 0.55))),
        ("bl", (0, int(h * 0.45), int(w * 0.55), h)),
        ("br", (int(w * 0.45), int(h * 0.45), w, h)),
    ]
    batch = []
    meta: list[tuple[str, list[float]]] = []
    for name, box in specs:
        x1, y1, x2, y2 = box
        if x2 <= x1 + 8 or y2 <= y1 + 8:
            continue
        crop = img.crop((x1, y1, x2, y2))
        batch.append(_preprocess_crop(crop))
        meta.append((name, [float(x1), float(y1), float(x2), float(y2)]))
    return np.stack(batch, axis=0).astype(np.float32), meta


def _sim_to_confidence(sim: float, margin_over_neg: float) -> float:
    z = (sim - MIN_FOOD_SIM) * 16.0 + max(margin_over_neg, 0.0) * 6.0 - 0.1
    conf = 1.0 / (1.0 + float(np.exp(-z)))
    return round(min(max(conf, 0.05), 0.98), 3)


def _sized_bbox(crop_name: str, bbox: list[float], w: int, h: int, label: str) -> list[float]:
    # Plate bbox is ~[0.04W..0.96W] (area ~0.85 WH).
    # Portion thresholds in Rust (`crates/vision/src/portion.rs`):
    #   < 0.12 = kecil, 0.12..0.25 = sedang, >= 0.25 = besar.
    # Side condiments default to ~0.09 of plate (kecil); regular items default to ~0.18 (sedang).
    side = 0.28 if label in SMALL_SIDE_LABELS else 0.40
    if crop_name in ("full", "center"):
        cx, cy = w * 0.5, h * 0.5
    else:
        cx = (bbox[0] + bbox[2]) * 0.5
        cy = (bbox[1] + bbox[3]) * 0.5
    hw, hh = (w * side) * 0.5, (h * side) * 0.5
    x1 = max(0.0, cx - hw)
    y1 = max(0.0, cy - hh)
    x2 = min(float(w), cx + hw)
    y2 = min(float(h), cy + hh)
    return [round(x1, 1), round(y1, 1), round(x2, 1), round(y2, 1)]


N_ALTERNATIVES = int(os.environ.get("DETECTOR_ALTERNATIVES", "4"))


def _alternatives(scores: np.ndarray, label: str, neg_margin: float) -> list[dict]:
    """The best other labels for the same region, so the app can offer "Bukan ini?"."""
    out: list[dict] = []
    for idx in np.argsort(-scores):
        alt = _food_labels[int(idx)]
        if alt == label:
            continue
        out.append({"label": alt, "confidence": _sim_to_confidence(float(scores[idx]), neg_margin)})
        if len(out) >= N_ALTERNATIVES:
            break
    return out


def detect_image(img: Image.Image) -> list[dict]:
    assert _sess is not None and _food_embs is not None and _food_bias is not None and _neg_embs is not None
    rgb = img.convert("RGB")
    w, h = rgb.size
    batch, meta = _make_crops(rgb)

    out = _sess.run(["pooler_output"], {"pixel_values": batch})[0]
    norms = np.linalg.norm(out, axis=-1, keepdims=True)
    img_embs = out / np.clip(norms, 1e-8, None)

    food_sims = img_embs @ _food_embs.T + _food_bias  # [C, N_food]
    neg_sims = img_embs @ _neg_embs.T  # [C, N_neg]

    # 1. Determine the primary dish from full + center crops.
    full_scores = food_sims[0]
    center_scores = food_sims[1] if len(meta) > 1 else food_sims[0]
    global_scores = 0.55 * full_scores + 0.45 * center_scores
    primary_idx = int(np.argmax(global_scores))
    primary_sim = float(max(full_scores[primary_idx], center_scores[primary_idx]))
    full_best_neg = float(neg_sims[0].max())

    if primary_sim < MIN_FOOD_SIM or full_best_neg > primary_sim - NEG_MARGIN:
        return []

    primary_label = _food_labels[primary_idx]
    accepted: dict[str, tuple[float, str, list[float]]] = {
        primary_label: (primary_sim, "center", [0.0, 0.0, float(w), float(h)])
    }
    alternatives: dict[str, list[dict]] = {
        primary_label: _alternatives(global_scores, primary_label, primary_sim - full_best_neg)
    }
    accepted_groups: set[str] = set()
    if primary_label in VISUAL_GROUPS:
        accepted_groups.add(VISUAL_GROUPS[primary_label])

    # 2. Check quadrants for genuinely distinct secondary foods on a multi-item plate.
    quad_candidates: list[tuple[float, str, float, str, list[float]]] = []
    for c_idx in range(2, len(meta)):
        crop_name, bbox = meta[c_idx]
        # Skip quadrants that look nearly identical to the full single-dish photo.
        if float(img_embs[c_idx] @ img_embs[0]) > 0.91:
            continue

        crop_food = food_sims[c_idx]
        crop_neg = float(neg_sims[c_idx].max())
        f_idx = int(np.argmax(crop_food))
        label = _food_labels[f_idx]
        if label == primary_label:
            continue

        sim = float(crop_food[f_idx])
        if sim < MIN_SECONDARY_SIM:
            continue
        if crop_neg > sim - 0.015:
            continue

        # Must clearly beat the primary dish inside this specific quadrant.
        lead_over_primary = sim - float(crop_food[primary_idx])
        grp = VISUAL_GROUPS.get(label)
        req_margin = SIBLING_MARGIN if (grp and grp in accepted_groups) else SECONDARY_MARGIN
        if lead_over_primary < req_margin:
            continue

        quad_candidates.append((lead_over_primary, label, sim, crop_name, bbox))

    quad_candidates.sort(key=lambda item: (item[0], item[2]), reverse=True)
    for _, label, sim, crop_name, bbox in quad_candidates:
        if len(accepted) >= MAX_ITEMS:
            break
        if label in accepted:
            continue
        grp = VISUAL_GROUPS.get(label)
        if grp and grp in accepted_groups and sim < primary_sim + 0.03:
            continue
        accepted[label] = (sim, crop_name, bbox)
        alternatives[label] = _alternatives(crop_food, label, sim - crop_neg)
        if grp:
            accepted_groups.add(grp)

    detections: list[dict] = [
        {
            "label": "plate",
            "confidence": 0.9,
            "bbox": [
                round(w * 0.04, 1),
                round(h * 0.04, 1),
                round(w * 0.96, 1),
                round(h * 0.96, 1),
            ],
        }
    ]
    ranked = sorted(accepted.items(), key=lambda kv: kv[1][0], reverse=True)
    for label, (sim, crop_name, bbox) in ranked:
        detections.append(
            {
                "label": label,
                "confidence": _sim_to_confidence(sim, sim - full_best_neg),
                "bbox": _sized_bbox(crop_name, bbox, w, h, label),
                "alternatives": alternatives.get(label, []),
            }
        )
    return detections


@app.get("/health")
def health() -> dict:
    if _sess is None:
        raise HTTPException(status_code=503, detail="model not loaded")
    return {
        "status": "ok",
        "model": "siglip2-base-patch16-224-q8",
        "labels": len(_food_labels),
    }


@app.post("/detect")
async def detect(image: UploadFile = File(...)) -> list[dict]:
    if _sess is None:
        raise HTTPException(status_code=503, detail="model not loaded")
    raw = await image.read()
    if not raw:
        raise HTTPException(status_code=422, detail="empty image")
    try:
        img = Image.open(io.BytesIO(raw))
        img.load()
    except Exception as exc:
        raise HTTPException(status_code=422, detail=f"invalid image: {exc}") from exc
    return detect_image(img)
