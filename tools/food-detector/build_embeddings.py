"""Precomputes normalized SigLIP2 text embeddings for all food and negative prompts.

Run once during deployment/setup so the live detector server only needs to load
`vision_model_quantized.onnx` (~91 MB) and `text_embeddings.npz` (~200 KB).
"""

import argparse
from pathlib import Path

import numpy as np
import onnxruntime as ort
from tokenizers import Tokenizer

from labels import FOOD_PROMPTS, NEGATIVE_PROMPTS

MAX_LEN = 64


def encode_texts(
    tokenizer: Tokenizer,
    sess: ort.InferenceSession,
    texts: list[str],
) -> np.ndarray:
    eos_id = tokenizer.token_to_id("<eos>")
    if eos_id is None:
        eos_id = 1
    pad_id = tokenizer.token_to_id("<pad>")
    if pad_id is None:
        pad_id = 0

    batch_ids = np.full((len(texts), MAX_LEN), pad_id, dtype=np.int64)
    for idx, text in enumerate(texts):
        # SigLIP2 recommends lowercase text with trailing <eos>.
        ids = tokenizer.encode(text.lower(), add_special_tokens=False).ids
        ids = ids[: MAX_LEN - 1] + [eos_id]
        batch_ids[idx, : len(ids)] = ids

    out = sess.run(["pooler_output"], {"input_ids": batch_ids})[0]
    norms = np.linalg.norm(out, axis=-1, keepdims=True)
    return (out / np.clip(norms, 1e-8, None)).astype(np.float32)


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--models-dir", type=Path, default=Path("models"))
    parser.add_argument("--out", type=Path, default=Path("models/text_embeddings.npz"))
    args = parser.parse_args()

    tokenizer = Tokenizer.from_file(str(args.models_dir / "tokenizer.json"))
    sess = ort.InferenceSession(
        str(args.models_dir / "text_model_quantized.onnx"),
        providers=["CPUExecutionProvider"],
    )

    food_labels: list[str] = []
    food_embs: list[np.ndarray] = []
    for label, prompts in FOOD_PROMPTS.items():
        embs = encode_texts(tokenizer, sess, prompts)
        mean = embs.mean(axis=0)
        mean = mean / max(float(np.linalg.norm(mean)), 1e-8)
        food_labels.append(label)
        food_embs.append(mean.astype(np.float32))

    neg_embs = encode_texts(tokenizer, sess, NEGATIVE_PROMPTS)

    np.savez(
        args.out,
        food_labels=np.array(food_labels),
        food_embs=np.stack(food_embs, axis=0),
        neg_embs=neg_embs,
    )
    print(
        f"Saved {len(food_labels)} food embeddings + {len(NEGATIVE_PROMPTS)} negative embeddings -> {args.out}"
    )


if __name__ == "__main__":
    main()
