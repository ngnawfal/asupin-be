# Changelog

## 0.1.0 — MVP backend
- Auth: register satu langkah (akun + profil + riwayat penyakit, 1 transaksi), login, Google, refresh (rotasi), logout.
- Profil & Medical Guard (rule engine berbasis tabel), pengingat makan, hapus akun.
- Rekomendasi berbasis budget (`/recommendations/search`, `/today`) dengan fallback radius → resep kos → budget terlalu rendah; lapisan LLM opsional (`LLM_ENABLED`).
- LokaMakan (nearby/vendor/menu), Tracker, Dashboard, Laporan mingguan, Edukasi.
- Mode Tanggal Tua (ILP, `good_lp`/microlp) dengan relaksasi batas kalori.
- Asisten AI (LLM OpenAI-compatible atau Anthropic): `POST /ai/food-text` dan `POST /ai/chat`.
- Quick Food Scan (sidecar HTTP atau ONNX via feature `onnx`), konfirmasi → log.
