# Asupin Backend

Backend REST API untuk **Asupin**, aplikasi mobile yang membantu mahasiswa makan sehat dengan budget terbatas. User memasukkan budget ("punya Rp20.000") dan lokasi GPS, lalu API mengembalikan warung dan menu terdekat yang **terjangkau, sesuai kebutuhan gizi, dan aman untuk riwayat penyakitnya**.

Ditulis dengan Rust (Axum, SQLx, PostgreSQL + PostGIS).

| | |
|---|---|
| Base URL (dev) | `https://asupinbe.nawf.dev/api/v1` |
| Swagger UI (dev) | `https://asupinbe.nawf.dev/docs` (Basic Auth, minta kredensial ke tim BE) |
| Kontrak API | [`docs/openapi.json`](docs/openapi.json) |
| Request/response tiap endpoint | [`docs/API.md`](docs/API.md) (contoh dari panggilan nyata; dibuat ulang dengan `python docs/gen_api_md.py`) |
| Dokumen PDF | [`docs/Asupin-Backend.pdf`](docs/Asupin-Backend.pdf) (dibuat ulang dengan `python docs/build_pdf.py`, butuh `pip install reportlab`) |
| Panduan frontend | [`README-frontend.md`](README-frontend.md) |
| Panduan deploy | [`deploy/README.md`](deploy/README.md) |
| Riwayat perubahan | [`CHANGELOG.md`](CHANGELOG.md) |

## Fitur

- **Register satu langkah:** akun, profil tubuh, dan riwayat penyakit dibuat dalam satu transaksi. Respons langsung memuat target gizi (BMR, TDEE, makro).
- **Rekomendasi berbasis budget:** `POST /recommendations/search` mencari menu di sekitar (PostGIS, radius 1,5 km lalu 3 km lalu 5 km), membuang yang melebihi budget, menyaring lewat Medical Guard, lalu memberi skor dari kecocokan gizi, budget, jarak, dan preferensi. Jika hasil kurang, ada fallback: radius diperluas, resep masak kos, atau info budget terlalu rendah.
- **Medical Guard:** rule engine berbasis tabel (GERD, diabetes, hipertensi, kolesterol, asam urat, alergi). Alergi selalu mengecualikan menu. Menu tanpa data bahan dilaporkan `medical_safe: null` (belum terverifikasi), tidak pernah dianggap aman.
- **LokaMakan:** daftar warung terdekat, detail warung, detail menu dengan label medis per menu.
- **Tracker dan dashboard:** catatan makan harian, sisa budget harian dan mingguan, sisa kebutuhan gizi, laporan mingguan dengan skor konsistensi dan saran.
- **Mode Tanggal Tua:** rencana menu hemat beberapa hari memakai ILP (`good_lp`), dengan relaksasi batas kalori dan angka `min_budget_needed_idr` jika budget tidak cukup.
- **Asisten AI (LLM):**
  - `POST /ai/food-text`: catat makanan dari teks bebas. Gizi diambil dari tabel TKPI jika cocok, estimasi AI ditandai `ai_estimate`.
  - `POST /ai/chat`: chat meminta rekomendasi. AI hanya memilih dari kandidat yang sudah lolos filter, tidak bisa menambah menu atau mengubah harga dan gizi.
  - Jika LLM gagal atau timeout, rekomendasi biasa tetap dikembalikan.
- **Quick Food Scan:** upload foto, deteksi makanan (YOLO), estimasi porsi, gizi, dan peringatan medis, lalu konfirmasi untuk membuat catatan. Aktif jika detector dikonfigurasi.
- **Edukasi:** tips gizi yang dipersonalisasi (kondisi medis dan tujuan) dengan bookmark.
- **Privasi:** `DELETE /account` menghapus semua data user, EXIF foto dibuang, foto scan disimpan maksimal 90 hari kecuali user setuju dipakai untuk training.

## Arsitektur

```mermaid
flowchart LR
    App[Aplikasi mobile] -->|HTTPS| CF[Cloudflare Tunnel]
    CF --> API[api · Axum]
    API --> DOM[domain · logika murni]
    API --> DB[db · SQLx]
    API --> VIS[vision · YOLO]
    API -->|opsional| LLM[LLM API]
    DB --> PG[(PostgreSQL + PostGIS)]
    VIS -->|sidecar HTTP / ONNX| MODEL[Model YOLO]
```

Workspace Cargo:

| Crate | Isi |
|---|---|
| `crates/domain` | Logika murni tanpa IO: nutrisi (BMR/TDEE/makro), Medical Guard, skor rekomendasi, jam buka, solver Mode Tanggal Tua, matematika laporan. Mudah dites tanpa DB atau HTTP. |
| `crates/db` | Repository SQLx (query runtime). Enum dibaca sebagai teks, geography lewat `ST_X/ST_Y`. |
| `crates/vision` | Pra/pasca-proses YOLOv8 (letterbox, NMS), estimasi porsi, sanitasi gambar, detector HTTP dan ONNX (feature `onnx`). |
| `crates/api` | Aplikasi Axum: routes, auth, error envelope, OpenAPI (utoipa), rate limit, layer LLM. |
| `tools/seeder` | Migrasi, data demo (warung, menu, resep, tips), dan akun demo. |
| `migrations/` | Skema PostgreSQL + PostGIS dan data referensi Medical Guard. |
| `deploy/` | Unit systemd, skrip setup server, unit Cloudflare Tunnel. |

## Daftar endpoint

Semua di bawah `/api/v1`. Selain `/auth/*` dan `/meta/*`, wajib header `Authorization: Bearer <access_token>`.

| Grup | Endpoint |
|---|---|
| Auth | `POST /auth/register`, `/auth/login`, `/auth/google`, `/auth/refresh`, `/auth/logout` |
| Meta (publik) | `GET /meta/register-options`, `/meta/medical-options` |
| Profil | `GET/PATCH /profile`, `POST /profile/nutri-setup`, `PUT /profile/medical`, `GET/PUT /profile/reminders`, `DELETE /account` |
| Dashboard | `GET /dashboard/summary` |
| LokaMakan | `GET /lokamakan/nearby`, `/lokamakan/vendors/{id}`, `/lokamakan/menus/{id}` |
| Rekomendasi | `POST /recommendations/search`, `GET /recommendations/today` |
| Tracker | `POST /tracker/log`, `GET /tracker/logs`, `PATCH/DELETE /tracker/logs/{id}` |
| Planner | `POST /planner/survival-mode`, `GET /planner/survival-mode/latest` |
| AI | `POST /ai/chat`, `/ai/food-text`, `/ai/food-scan`, `/ai/food-scan/{scan_id}/confirm` |
| Edukasi | `GET /education/tips`, `/education/bookmarks`, `POST/DELETE /education/tips/{id}/bookmark` |
| Laporan | `GET /reports/weekly` |
| Infra (root) | `GET /health`, `/ready` |

Konvensi:
- Sukses `{ "status": "success", "data": ... }`, error `{ "status": "error", "error": { "code", "message", "fields"?, "details"? } }`.
- JSON `snake_case`, uang integer Rupiah (`*_idr`), tanggal `YYYY-MM-DD`, waktu RFC 3339, ID berupa UUID.
- Kode error: `VALIDATION_ERROR` (422), `UNAUTHORIZED` (401), `FORBIDDEN` (403), `NOT_FOUND` (404), `CONFLICT` (409), `PROFILE_REQUIRED` (409), `RATE_LIMITED` (429), `INFEASIBLE_PLAN` (422), `UNAVAILABLE` (503), `INTERNAL` (500).
- Rate limit: `/auth/*` 10 per menit per IP, rekomendasi 30 per menit per user, AI 30 per jam per user, scan 20 per jam per user.

## Menjalankan di lokal

Prasyarat: Rust stable, PostgreSQL 16 dengan PostGIS 3 (atau Docker).

```bash
docker compose up -d                 # postgis/postgis:16-3.4 dan MinIO
cp .env.example .env                 # isi DATABASE_URL dan JWT_SECRET (min. 32 karakter)
cargo run -p seeder                  # migrasi + data demo + akun demo
cargo run -p api                     # http://localhost:8080  (/docs jika ENABLE_DOCS=true)
```

Akun demo (hanya untuk dev): `demo@asupin.id` / `demo12345`. Area demo berpusat di `-6.9825, 110.4093` (Semarang).

Contoh cepat:

```bash
curl -s -X POST localhost:8080/api/v1/auth/login -H 'content-type: application/json' \
  -d '{"email":"demo@asupin.id","password":"demo12345"}'

curl -s -X POST localhost:8080/api/v1/recommendations/search \
  -H "authorization: Bearer <access_token>" -H 'content-type: application/json' \
  -d '{"budget_idr":20000,"lat":-6.9825,"lng":110.4093}'
```

## Konfigurasi

Semua lewat environment (lihat [`.env.example`](.env.example)).

| Variabel | Keterangan |
|---|---|
| `APP_ENV` | `local`, `dev`, atau `production`. Production menolak start jika `ENABLE_DOCS=true`. |
| `APP_HOST`, `APP_PORT` | Alamat bind (default `0.0.0.0:8080`). |
| `DATABASE_URL` | PostgreSQL dengan ekstensi `postgis` dan `pg_trgm`. |
| `JWT_SECRET` | Minimal 32 karakter. Access token 15 menit, refresh 30 hari. |
| `GOOGLE_CLIENT_IDS` | Client ID untuk login Google (dipisah koma). |
| `ENABLE_DOCS`, `DOCS_BASIC_USER`, `DOCS_BASIC_PASSWORD` | Swagger UI di `/docs`. Di luar `local` wajib Basic Auth. |
| `TRUST_PROXY` | `true` hanya di belakang proxy/tunnel yang menimpa `X-Forwarded-For`. |
| `CORS_ORIGINS` | Origin web yang diizinkan. Kosong berarti CORS mati (cukup untuk mobile). |
| `DETECTOR`, `DETECTOR_URL`, `MODEL_PATH`, `MODEL_LABELS` | Food scan: `none`, `http` (sidecar Python), atau `onnx`. |
| `SCAN_UPLOAD_DIR`, `S3_*` | Penyimpanan foto: S3-compatible jika `S3_ENDPOINT` dan `S3_BUCKET` diisi, jika tidak folder lokal. |
| `LLM_ENABLED`, `LLM_PROVIDER`, `LLM_API_KEY`, `LLM_BASE_URL`, `LLM_MODEL` | Asisten AI. Provider `openai` (OpenAI-compatible: Groq, OpenAI, OpenRouter, dll.) atau `anthropic`. |
| `RUN_MIGRATIONS` | Jalankan migrasi saat start (default `true`). |

## Pengujian dan kualitas

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
DATABASE_URL=postgres://user:pass@localhost:5432/postgres cargo test --workspace
```

- Tes `domain` dan `vision` adalah unit test murni.
- Tes HTTP di `crates/api/tests/api.rs` memakai `#[sqlx::test]`: tiap tes mendapat database sementara dengan PostGIS, sehingga `DATABASE_URL` harus mengarah ke server dengan hak superuser. Detector YOLO dan LLM dimock di tes.
- CI (`.github/workflows/ci.yml`) menjalankan fmt, clippy, tes dengan service PostGIS, dan mengekspor OpenAPI.

Ekspor ulang kontrak setelah mengubah endpoint:

```bash
cargo run -p api --bin export_openapi > docs/openapi.json
```

## Deploy

Server dev berjalan di Ubuntu dengan systemd dan Cloudflare Tunnel (API hanya mendengarkan `127.0.0.1`). Binary di-cross-compile dengan `cargo zigbuild`. Langkah lengkap ada di [`deploy/README.md`](deploy/README.md).

## Food scan (opsional)

Scan tidak aktif secara default (`DETECTOR=none`, endpoint menjawab 503). Untuk mengaktifkan, siapkan model YOLOv8 hasil ekspor ONNX beserta `labels.json`, lalu pilih:
- `DETECTOR=http` dengan sidecar Python/Ultralytics yang menyediakan `POST /detect` dan `GET /health`, atau
- `DETECTOR=onnx` dan build `cargo build -p api --features onnx` (butuh ONNX Runtime di mesin).

Label kelas model dipetakan ke tabel `food_items.yolo_label`. Hasil scan selalu `needs_confirmation: true` karena porsi dari foto 2D hanyalah estimasi.

## Data demo

`seed/` berisi data **sintetis** untuk pengembangan: 30 warung contoh di sekitar titik demo, 100 menu dengan komposisi bahan bergaya TKPI, 23 resep masak kos, dan 24 tips. Nilai gizi dan harga bukan hasil survei. Ganti dengan data nyata (TKPI Kemenkes, survei warung) sebelum dipakai pengguna sungguhan, dan tinjau aturan Medical Guard bersama ahli gizi.

## Catatan dan batasan

- Informasi medis di aplikasi bukan pengganti saran dokter atau ahli gizi. Setiap respons medis memuat `disclaimer`.
- Rate limiter berjalan di memori satu proses. Untuk banyak instance perlu Redis.
- Akun demo ada di server dev. Hapus sebelum ada pengguna sungguhan.
