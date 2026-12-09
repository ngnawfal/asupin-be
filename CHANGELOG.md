# Changelog

## Belum dirilis
- Integrasi katalog restoran & tempat makan eksternal via API terpisah (`GRAB_API_URL` + `GRAB_API_TOKEN`).
- Warung kini membawa data tempat asli: `maps_url` pendek (`?cid=`), `photo_url`, `rating`,
  `reviews_count`, `category`, `price_range`, `description`, dan `open_hours` nyata (migrasi
  `20260103000001_vendor_gmaps_details.sql`). Field ini muncul di `/lokamakan/*` dan
  `/recommendations/search`.
- `POST /ai/chat` menyertakan link Google Maps tiap warung di akhir jawaban, dan prompt-nya boleh
  menyebut rating/ulasan/jam buka hanya bila kandidat memang punya datanya.

## 0.1.0 — MVP backend
- Auth: register satu langkah (akun + profil + riwayat penyakit, 1 transaksi), login, Google, refresh (rotasi), logout.
- Profil & Medical Guard (rule engine berbasis tabel), pengingat makan, hapus akun.
- Rekomendasi berbasis budget (`/recommendations/search`, `/today`) dengan fallback radius → resep kos → budget terlalu rendah; lapisan LLM opsional (`LLM_ENABLED`).
- LokaMakan (nearby/vendor/menu), Tracker, Dashboard, Laporan mingguan, Edukasi.
- Mode Tanggal Tua (ILP, `good_lp`/microlp) dengan relaksasi batas kalori.
- Cakupan otomatis: warung dari OpenStreetMap sebagai kandidat belum terverifikasi dengan menu estimasi (`is_estimate`), `maps_url` di hasil, atribusi OSM, `tools/importer` untuk OSM dan CSV.
- Asisten AI (LLM OpenAI-compatible atau Anthropic): `POST /ai/food-text` dan `POST /ai/chat`.
- Quick Food Scan (sidecar HTTP atau ONNX via feature `onnx`), konfirmasi → log.
