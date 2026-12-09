# Handoff: status Asupin backend

Dokumen untuk AI/developer berikutnya. **Jangan menulis kredensial di repo ini (repo publik).** Password SSH, kunci LLM, dan password Swagger ada di server (`/etc/asupin/asupin.env`) dan di pemilik proyek.

Terakhir diperbarui: sesi persiapan lomba Techcomfest 2027 (Web App, sub-tema 3).

## 1. Ringkasan sistem

- Rust (Axum) + PostgreSQL 16 + PostGIS. Workspace: `crates/{domain,db,vision,api}`, `tools/{seeder,importer}`.
- 35 operasi / 31 path di `/api/v1`: auth, profil, Medical Guard, rekomendasi, LokaMakan, tracker, dashboard, laporan, planner "tanggal tua", AI (`/ai/chat`, `/ai/food-text`, `/ai/food-scan` + confirm), edukasi, `DELETE /account`.
- Kontrak: `docs/openapi.json` (hasil `cargo run -p api --bin export_openapi`), `docs/API.md`, `docs/Asupin-Backend.pdf`. Panduan FE: `README-frontend.md`.
- Live: `https://asupinbe.nawf.dev/api/v1` (Cloudflare tunnel ke VPS, service `asupin-api` + `cloudflared-asupin`). Detail deploy: `deploy/README.md`.

## 2. Yang sudah dikerjakan

### MVP (sudah live)
- Seluruh endpoint di atas, tes integrasi, dokumentasi, PDF, deploy ke VPS.
- LLM client: `LLM_PROVIDER=openai|anthropic` (produksi memakai endpoint OpenAI-compatible).
- Medical Guard: menyaring menu menurut kondisi (mis. GERD) dan alergi; hasil `medical_safe` true/false/null.

### Cakupan area otomatis (sesi terakhir, sudah live)
- Migrasi `20260102000001_area_coverage.sql`: `vendors.source/source_ref/maps_url`, `menus.is_estimate`, tabel `area_syncs`.
- `crates/domain/src/coverage.rs`: klasifikasi warung dari nama, template menu per arketipe (warung, penyetan, ayam geprek, bakso, soto, mie ayam) dari tabel `food_items`, parser Overpass dan jam buka, `cell_key`.
- `crates/db/src/coverage.rs`: `import_place` (idempotent per `source_ref`), `mark_area` (struct `AreaSync`), cek kesegaran sel.
- `crates/api/src/coverage.rs` `ensure_area`: dipanggil di search, nearby, planner. Mengambil dari Overpass bila warung di sekitar kurang dari `AREA_SYNC_MIN_VENDORS`. Batas 12 sinkronisasi per jam, sel segar 30 hari (10 menit bila gagal), kunci per sel, kegagalan tidak pernah menggagalkan request.
- Beberapa mirror Overpass di `OVERPASS_URL` (dipisah koma, dicoba berurutan, 10 detik per mirror). Server publik sering penuh atau membalas HTML.
- Kebijakan data estimasi (jangan diubah tanpa keputusan pemilik):
  - menu estimasi tidak pernah `medical_safe: true` (null atau false);
  - user beralergi: menu estimasi **tetap tampil dengan peringatan** `estimate_allergy_check` (warn, bukan exclude); konflik tag tetap mengeluarkan menu;
  - menu terverifikasi diutamakan (`ESTIMATE_PENALTY = 0.10`);
  - klasifikasi **hanya dari nama** (cuisine OSM `indonesian` saja tidak cukup); kategori Google spesifik ("Warung makan", "Indonesian restaurant") dihitung; ada daftar veto (sate, gudeg, bebek, ronde, susu, dll.).
- Field respons baru: `is_estimate`, `data_source`, `maps_url`, `attribution` (atribusi OSM wajib), di RecItem/VendorSummary/VendorDetail/MenuDto/RecommendationData/NearbyData.
- `tools/importer`: `importer osm --lat --lng --radius` dan `importer csv --file x.csv` (kolom tidak peka huruf besar: name, latitude/longitude atau coordinates, kgmid/place_id/cid, link, main_category/categories, address, is_permanently_closed).
- `/ai/chat`: bila ada lokasi tapi nol kandidat, model AI tidak dipanggil. Respons: `items: []`, `ai_used: false`, `empty_reason` (`no_vendors_nearby` | `budget_too_low`), `candidates_count`, `has_location`, teks jujur plus ide resep rumahan.

### Fitur lomba (sub-tema 3, Smart Lifestyle & Digital Wellbeing)
- **Protokol krisis** (`domain::crisis`, dipakai di `/ai/chat`): pesan berisi niat bunuh diri atau melukai diri dijawab dengan teks tetap + Healing119.id (119 ekstensi 8, diverifikasi dari situs Kemenkes) dan 112, tanpa memanggil model dan walau AI dimatikan; `ChatData.crisis = true`.
- **Mood check-in** (`/wellbeing/mood`, tabel `mood_checkins`) dan **skor wellbeing mingguan** di `/reports/weekly` (`domain::wellbeing`: keteraturan makan 35, gizi 30, budget 15, mood 20; bobot dinormalkan tanpa mood; pengamatan berupa kecenderungan, bukan sebab).
- **Akses tamu** `POST /auth/guest` (`GUEST_ENABLED`), akun sementara 24 jam berprofil GERD + alergi kacang, dibersihkan tiap jam.
- **Prewarm area** `PREWARM_AREAS` saat start dan harian.
- **Web Push pengingat makan** (`push.rs`, `/push/*`, tabel `push_subscriptions`, `VAPID_PRIVATE_KEY`): pengirim per menit, dilewati bila user baru mencatat makan (90 menit).

### Tes dan kualitas (hasil terakhir)
Semua tes lolos (api 32, domain 65, vision 18, importer 2). Empat tes lama sempat gagal di HEAD `9f3ef61`; penyelidikan menunjukkan itu **tes basi setelah perubahan perilaku yang disengaja**, bukan bug: `/recommendations/search` kini memberi 1 menu per warung (`max_per_vendor: Some(1)`, sehingga tangga radius melebar ke 5 km bila kurang dari 3 warung), `safe_only` di LokaMakan membuang menu berpenalti >= 0,5 (mis. pedas untuk GERD), dan chat hanya mencari makan bila niatnya eksplisit (kata seperti "carikan"), dengan kata sisa menjadi istilah pencarian. Tesnya sudah diperbarui ke perilaku baru. Catatan lama:
`cargo test --workspace` dengan `DATABASE_URL`: api 28 integrasi + 17 unit, domain 49, vision 18, importer 2. `cargo clippy --workspace --all-targets -- -D warnings` dan `cargo fmt --all --check` bersih.

## 3. Temuan penting (baca sebelum bekerja)

1. **OSM tipis di kota kecil.** Titik GPS nyata pengguna (-6.828298, 110.890932, Kudus) punya 0 tempat makan OSM dalam 2,5 km; 10 pada 6 km. Google Maps punya banyak. Penemuan OSM tidak menyelesaikan cakupan di daerah seperti ini. Hasil: chat mengembalikan `no_vendors_nearby`.
2. Data seed sintetis hanya di sekitar Semarang (-6.9825, 110.4093). Akun demo `demo@asupin.id` / `demo12345` ada lokal dan di VPS; **hapus sebelum pengguna nyata banyak**.
3. Mesin rekomendasi mengembalikan `fallback: budget_too_low` juga saat tidak ada warung sama sekali (tanpa `min_price_nearby_idr`). Hanya anggap anggaran sebagai penyebab bila `min_price_nearby_idr` terisi.
4. `DETECTOR=none` di produksi, jadi `/ai/food-scan` membalas 503. Scan butuh layanan detektor (`DETECTOR=http`, `DETECTOR_URL`).
5. `CORS_ORIGINS` kosong di server; FE memakai rewrite Next.js sehingga tidak butuh CORS.
6. Pertama kali sebuah sel diambil, request bisa 9 sampai 20 detik (menunggu Overpass). Timeout lapisan request 30 detik.

## 4. Keputusan terbuka (tunggu pemilik)

- **Sumber data tempat eksternal:** menggunakan API terpisah (`GRAB_API_URL` + `GRAB_API_TOKEN`) dengan fallback OSM di `crates/api/src/coverage.rs`.
- Kebijakan alergi untuk menu estimasi: tetap warn (sekarang) atau exclude penuh.
- Panel admin (CRUD warung/menu, peta permintaan kosong, role admin, log permintaan): sudah didiskusikan, belum dimulai.

## 5. Frontend (repo `Nareswara05/Asupin-NextJS`, privat)

Review dari membaca kode (belum dijalankan). Pekerjaan ada di branch `tes-dev`; `main` masih boilerplate.

- Struktur sesuai: `app/<fitur>/page.tsx`, `components/{layout,providers,ui}`, `lib/{api,types,format}.ts`. Klien API mencakup semua endpoint; tipe cocok dengan OpenAPI kecuali field baru.
- Perlu diperbaiki di FE:
  1. Resep rumahan: FE membaca `price_idr`/`estimated_cost_idr`/`id`, BE mengirim `cost_idr`/`recipe_id` (+ `steps`, `needs_rice_cooker`). Ganti tipe `HomeRecipe` sesuai `RecipeDto`.
  2. Pakai `is_estimate` (label "Estimasi"), `maps_url`, `data_source`, dan tampilkan `attribution`.
  3. Tambah `estimate_allergy_check` ke `RULE_KEY_LABELS` (`lib/format.ts`).
  4. Label "Dipilih oleh AI" hanya bila `items` tidak kosong dan `ai_used` true; gunakan `empty_reason` untuk pesan kosong.
  5. `SurvivalMeal.vendor_name` ada di tipe FE tapi tidak dikirim BE.
  6. `app/asisten/page.tsx` ~31 KB satu file (pecah per tab); belum ada tes; token di `localStorage`.

## 6. Cara bekerja

```bash
# lokal (Postgres di C:\dev_pg, service postgres2, port 5432)
env DATABASE_URL=postgres://asupin:asupin@localhost:5432/asupin cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
cargo run -p api --bin export_openapi > docs/openapi.json   # setelah mengubah DTO
```

- Shell pengembang punya `DATABASE_URL` lain (trade_journal); selalu teruskan `DATABASE_URL` eksplisit atau jalankan API dengan `env -u DATABASE_URL`.
- `api.exe` yang berjalan mengunci binary; hentikan sebelum `cargo build/test`.
- Rilis Linux: `cargo zigbuild --release --target x86_64-unknown-linux-gnu.2.35 -p api --bin api` (juga `-p importer`, `-p seeder`; satu per satu bila `-p` ganda tidak menghasilkan semua binary). Perlu `CARGO_ZIGBUILD_ZIG_PATH` ke `zig.exe` dari paket Python `ziglang`.
- Deploy: unggah ke `~/asupin-deploy/`, `sudo install -o asupin -g asupin -m 755 <bin> /opt/asupin/bin/`, `sudo systemctl restart asupin-api`. Migrasi berjalan saat start (`RUN_MIGRATIONS=true`). Variabel area: `AREA_SYNC_ENABLED=true`, `AREA_SYNC_MIN_VENDORS`, `OVERPASS_URL`.
- Bila DNS lokal belum mengenali domain: `curl --resolve asupinbe.nawf.dev:443:172.67.219.94 ...`.
- Commit bertahap kecil (pemilik ingin progres terlihat di GitHub); jangan memasukkan `WhatsApp Image ... .jpeg` di root.
- Reset data hasil penemuan di server bila aturan klasifikasi berubah: `delete from vendors where source='osm'; delete from area_syncs;` (lewat `sudo -u postgres psql -d asupin`).

## 7. Urutan lanjut yang disarankan

1. Dapatkan keputusan A/B di bagian 4, lalu implementasikan sumber Google atau impor CSV untuk Kudus dan sekitarnya.
2. Hapus akun demo; ganti kredensial yang sempat terlihat di chat (SSH, LLM, password docs).
3. Aktifkan detektor makanan agar `/ai/food-scan` berfungsi, atau sembunyikan tab itu di FE.
4. Perbaikan FE di bagian 5.
5. Opsional: panel admin dan log permintaan kosong untuk memprioritaskan area impor.

## 8. Lomba Techcomfest 2027 (Web Application), ringkasan untuk pelanjut

- Sub-tema yang dipilih: **3, Smart Lifestyle & Digital Wellbeing (SDG 3)**. Bobot nilai: fungsionalitas 30, kesesuaian tema 25, UI/UX 25, video 20. Batas kumpul **18 Desember 2026 23.59 WIB** (link web yang di-hosting, video demo di Google Drive akses viewer, GitHub; BE dan FE terpisah harus dijadikan **monorepo**). Final luring di Polines 27 Januari 2027. Dilarang: template, website builder, unsur promosi/SARA, melanggar hukum. Ikon/logo/font disediakan peserta.
- **Status deploy:** BE live di `asupinbe.nawf.dev` (build dari `main`), dengan `GUEST_ENABLED=true`, `PREWARM_AREAS` Polines dan Semarang, dan `VAPID_PRIVATE_KEY` (hanya di `/etc/asupin/asupin.env`). Cadangan binary sebelumnya: `/opt/asupin/bin/api.prev` (rollback: salin balik lalu `systemctl restart asupin-api`).
- **Repo FE** (`Nareswara05/Asupin-NextJS`, privat): kerja di branch **`feat/sync-be-maps-coverage`** (push biasa, tanpa force; jangan menyentuh `main`/`tes-dev`/`shobri-fe`). Vercel `asupin.vercel.app` pernah menayangkan boilerplate Create Next App karena `main` belum berisi aplikasi: **pastikan yang di-deploy adalah branch yang benar** sebelum submit.
- Fitur FE sesi ini: tombol "Pilihkan aku", mood check-in, skor wellbeing, Mode Tenang (napas 4-4-6), kartu krisis di chat, akses tamu, PWA + Web Push. Semua diverifikasi di browser terhadap API live.
- **Belum dikerjakan:** monorepo, video demo, keputusan soal GrabFood (kode klien kini hanya memanggil `grab.nawf.dev`; repo layanan itu harus privat dan app harus tetap jalan penuh tanpanya), penggantian kredensial yang pernah tampil di chat, penghapusan akun demo, penyelidikan mengapa FE di Vercel belum berisi app.
- Jangan commit `session-*.md` (ekspor percakapan, berisi kredensial) atau `WhatsApp Image*`: sudah di `.gitignore`.
- Skor wellbeing: hari yang belum selesai tidak dinilai (regularity/nutrition `null`), jam buka `24:00` kini dibaca benar, dan makanan di bawah 300 kkal dan 10 g protein dikenai penalti agar "nasi putih 1/2 porsi" tidak jadi rekomendasi teratas.

