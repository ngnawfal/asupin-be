# Seed & Nutrition Data

- `food_items.csv`: 1.190+ bahan & pangan Indonesia (`name,tkpi_code,yolo_label,default_portion_g,kcal/protein/carbs/fat_per_100g,tags`).
  - 51 item inti untuk pemetaan `yolo_label` Quick Food Scan & template menu harian.
  - 1.140+ pangan lokal Indonesia bersumber dari **Tabel Komposisi Pangan Indonesia (TKPI, Kemenkes RI / Panganku.org)** melalui [`intanypurbasari/food-nutrition`](https://github.com/intanypurbasari/food-nutrition) (lisensi MIT), dengan tag Medical Guard diturunkan dari kadar natrium (≥400 mg), gula (≥15 g), lemak jenuh (≥5 g), metode olahan, dan alergen.
  - Untuk memperbarui dari sumber TKPI: `python tools/seeder/import_tkpi.py`.
- `vendors.csv`: 30 vendor demo di pusat Semarang (-6.9825, 110.4093); area lain otomatis diperkaya dari Google Maps + GrabFood.
- `menus.csv` & `menu_components.csv`: menu terverifikasi demo; gizi dihitung seeder dari komponen `food_items`.
- `menus_manual.csv`: menu contoh tanpa komponen (jalur "unverified").
- `recipes.csv`: resep hemat anak kos untuk fallback *Mode Tanggal Tua*.
- `tips.csv`: artikel singkat edukasi gizi & kondisi medis.

Jalankan: `cargo run -p seeder` (opsi `--dir`, `--database-url`); idempoten, menjalankan migrasi dulu, juga membuat akun demo.
