# Seed & Nutrition Data

- `food_items.csv`: 1.190+ bahan & pangan Indonesia (`name,tkpi_code,yolo_label,default_portion_g,kcal/protein/carbs/fat_per_100g,tags`).
  - 51 item inti untuk pemetaan `yolo_label` Quick Food Scan & template menu harian.
  - 1.140+ pangan lokal Indonesia bersumber dari **Tabel Komposisi Pangan Indonesia (TKPI, Kemenkes RI / Panganku.org)** melalui [`intanypurbasari/food-nutrition`](https://github.com/intanypurbasari/food-nutrition) (lisensi MIT), dengan tag Medical Guard diturunkan dari kadar natrium (≥400 mg), gula (≥15 g), lemak jenuh (≥5 g), metode olahan, dan alergen.
  - Untuk memperbarui dari sumber TKPI: `python tools/seeder/import_tkpi.py`.
- `vendors.csv`: 30 vendor demo di pusat Semarang (-6.9825, 110.4093); area lain otomatis diperkaya dari Google Maps + GrabFood.
- `menus.csv` & `menu_components.csv`: menu terverifikasi demo; gizi dihitung seeder dari komponen `food_items`.
- `menus_manual.csv`: menu contoh tanpa komponen (jalur "unverified").
- `recipes.csv`: 47 resep hemat anak kos (langkah masak, biaya, gizi, tag Medical Guard) untuk *Mode Tanggal Tua*. Biaya dan gizi adalah **estimasi** porsi satu kali makan, bukan hasil hitung TKPI. `cargo run -p seeder -- --only-recipes` memperbarui resep saja (upsert per judul) tanpa menyentuh vendor, menu, atau pengguna.
- `tips.csv`: artikel singkat edukasi gizi & kondisi medis.

Jalankan: `cargo run -p seeder` (opsi `--dir`, `--database-url`); idempoten, menjalankan migrasi dulu, juga membuat akun demo.

## Quick Food Scan vocabulary (387 labels)

| Tier | Source | Nutrition |
|---|---|---|
| 43 base foods | `food_items.csv` (`yolo_label` column) | TKPI / hand-checked |
| 165 curated dishes | `scan_dishes.csv` + `tools/food-detector/dish_prompts.py` | **estimates** of typical values (4p+4c+9f kcal), not TKPI; always confirmed by the user |
| 25 well-known TKPI dishes + 154 ingredients | `tkpi_dish_labels.csv` (generated), `ingredient_prompts.py` | official TKPI row of the same name |

`python tools/food-detector/build_vocab.py` rebuilds `models/text_embeddings.npz` and `tkpi_dish_labels.csv`;
`cargo run -p seeder -- --only-foods` loads the food table without touching vendors, menus or users.
Adding a food needs no training: prompts, a `food_items` row, and a rebuild.

Measured zero-shot accuracy (`tools/food-detector/evaluate.py`; photos from Hugging Face
`rzyuanda/indonesian_food_v2` (173 photos, 23 dish classes) and `SunnyAgarwal4274/Food_and_Vegetables` (192 photos, 32 classes),
used only for evaluation and not redistributed):

| Photos | top-1 | top-5 candidates |
|---|---|---|
| Indonesian dishes | 29% | 59% |
| Vegetables and fruit | 68% | 89% |

Dish accuracy is modest, which is why every result is labelled an estimate, shows the runner-up candidates
and a search box ("Bukan ini?"), and must be confirmed before it is saved.
