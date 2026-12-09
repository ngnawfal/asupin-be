# Asupin API — Serah Terima Frontend

## Base URL
| Lingkungan | URL |
|---|---|
| Lokal | `http://localhost:8080/api/v1` (port ikut `APP_PORT`) |
| Emulator Android | `http://10.0.2.2:8080/api/v1` |
| LAN | `http://<IP-laptop>:8080/api/v1` |
| **Dev / Demo (live)** | `https://asupinbe.nawf.dev/api/v1` |

Simpan base URL di env frontend (jangan hardcode).

## Kontrak
- Spesifikasi: `docs/openapi.json` di repo. Di server dev juga ada Swagger UI `https://asupinbe.nawf.dev/docs` dan `/openapi.json` (Basic Auth, username `asupin-docs`, password diminta ke tim BE). Produksi nonaktif.
- JSON `snake_case`. Uang = integer Rupiah (`*_idr`). Tanggal `YYYY-MM-DD`. Waktu RFC 3339.
- ID memakai **UUID mentah** (tanpa prefix).
- Sukses: `{ "status": "success", "data": ... }`
- Error: `{ "status": "error", "error": { "code", "message", "fields"?, "details"? } }`

| HTTP | `code` | Catatan |
|---|---|---|
| 401 | `UNAUTHORIZED` | token salah/kedaluwarsa → panggil `/auth/refresh` sekali, ulangi request, gagal lagi → logout |
| 403 | `FORBIDDEN` | |
| 404 | `NOT_FOUND` | |
| 409 | `CONFLICT` | mis. email sudah terdaftar, scan sudah dikonfirmasi |
| 409 | `PROFILE_REQUIRED` | akun (mis. Google) belum punya profil gizi → arahkan ke `POST /profile/nutri-setup` |
| 422 | `VALIDATION_ERROR` | `fields` = `{nama_field: pesan}`, tampilkan di bawah input |
| 422 | `INFEASIBLE_PLAN` | Mode Tanggal Tua; `details.min_budget_needed_idr` |
| 429 | `RATE_LIMITED` | auth 10/menit/IP, rekomendasi 30/menit/user, scan 20/jam/user |
| 503 | `UNAVAILABLE` | fitur scan belum aktif / layanan luar down |

Menambah field baru di response = aman (abaikan field tak dikenal). Mengubah/menghapus field = breaking, dicatat di `CHANGELOG.md`.

## Alur MVP
1. `GET /meta/register-options` → isi form (kegiatan harian, riwayat penyakit, alergi).
2. `POST /auth/register` (nama, email, password, `birth_date`, TB, BB, gender, `activity_level`, `medical_conditions[]`, `allergies[]`) → `access_token` (15 mnt), `refresh_token` (30 hari), target gizi.
3. Dashboard: `GET /dashboard/summary?lat=&lng=`; user mengetik budget → `POST /recommendations/search {budget_idr, lat, lng}`.
4. "Catat ke Tracker": `POST /tracker/log {source:"menu", menu_id, recommendation_id}` (gizi diambil server dari menu).
5. Scan: `POST /ai/food-scan` (multipart field `image`, maks 5 MB) → tampilkan estimasi → `POST /ai/food-scan/{scan_id}/confirm`.

6. Asisten AI (butuh `LLM_ENABLED` di BE, kalau mati → 503 `UNAVAILABLE`):
   - `POST /ai/food-text {text}` → catat makanan dari teks bebas ("nasi goreng + es teh manis"). Item `source:"database"` (tabel TKPI) lebih andal dari `"ai_estimate"`. Selalu `needs_confirmation:true`: simpan lewat `POST /tracker/log` `source:"manual"`.
   - `POST /ai/chat {message, lat?, lng?, budget_idr?}` → `reply` + `items` (menu yang dipilih AI, hanya dari kandidat yang sudah lolos Medical Guard). `ai_used:false` = AI gagal, `items` berisi rekomendasi biasa. Batas 30 request/jam/user.

7. Data estimasi: item dengan `is_estimate: true` berasal dari penemuan otomatis (menu dan harga perkiraan). Tampilkan label "Estimasi" dan jangan tampilkan sebagai aman; `medical_safe` selalu `null` atau `false`. Setiap item punya `maps_url` (tombol "Buka di Google Maps"). Bila `attribution` terisi, tampilkan teksnya. Pencarian pertama di area baru bisa memakan beberapa detik karena data diambil dulu.

`medical_safe`: `true` aman, `false` melanggar aturan, `null` **belum terverifikasi** (data bahan belum lengkap) — jangan tampilkan sebagai aman. Setiap response medis memuat `disclaimer`.

## Akun demo
`demo@asupin.id` / `demo12345` (dibuat oleh `cargo run -p seeder`; area demo di sekitar `-6.9825, 110.4093`).

### Chat kosong (`/ai/chat`)
Jika `items` kosong dan `has_location` true, lihat `empty_reason`: `no_vendors_nearby` (belum ada warung di data kami dalam radius itu) atau `budget_too_low`. `reply` sudah berisi kalimat siap tampil dan model AI tidak dipanggil, jadi tampilkan label "Dipilih oleh AI" hanya bila `items` tidak kosong dan `ai_used` true. `candidates_count` = jumlah menu yang lolos filter.

## Digital wellbeing (sub-tema 3)

- **Mood check-in:** `POST /wellbeing/mood` `{mood 1-5, stress? 1-5, note? <=200}`; `GET /wellbeing/mood?days=14` mengembalikan `checkins`, `avg_mood`, `checked_in_today` (sembunyikan ajakan check-in bila true); `DELETE /wellbeing/mood/{id}` untuk membatalkan.
- **Skor wellbeing:** `GET /reports/weekly` kini memuat `wellbeing`: `score` (0-100 atau `null` bila belum ada data), `level` (`seimbang` | `cukup` | `perlu_perhatian`), `components` (keteraturan makan, gizi, budget, mood), `insights` (maks 3, berupa kecenderungan, tampilkan apa adanya). Skor adalah alat refleksi, bukan diagnosis.
- **Protokol krisis di chat:** bila `crisis: true`, `reply` adalah pesan tetap dari server dengan layanan Healing119.id (Kemenkes: telepon 119 ekstensi 8, atau WhatsApp lewat healing119.id) dan 112. Model AI tidak dipanggil dan `items` kosong. Tampilkan sebagai kartu keselamatan, bukan bubble biasa, dan jangan tambah nomor lain.
- **Akses tamu:** `POST /auth/guest` (tanpa body) membuat akun sementara 24 jam berprofil contoh (maag/GERD + alergi kacang). Aktif bila `GUEST_ENABLED=true`; 404 bila mati.
- **Pengingat makan (Web Push):** `GET /push/vapid-key` -> `public_key` untuk `pushManager.subscribe`; `POST /push/subscribe` (kirim `subscription.toJSON()`), `DELETE /push/subscribe` `{endpoint}`, `POST /push/test`. Jam pengingat tetap di `PUT /profile/reminders`. Server mengirim hanya bila user belum mencatat makan dalam 90 menit terakhir. 503 bila `VAPID_PRIVATE_KEY` belum diset.
