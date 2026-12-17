# Seed & Nutrition Data

- `food_items.csv`: 1.190+ bahan & pangan Indonesia (`name,tkpi_code,yolo_label,default_portion_g,kcal/protein/carbs/fat_per_100g,tags`).
  - 51 item inti untuk pemetaan `yolo_label` Quick Food Scan & template menu harian.
  - 1.140+ pangan lokal Indonesia bersumber dari **Tabel Komposisi Pangan Indonesia (TKPI, Kemenkes RI / Panganku.org)** melalui [`intanypurbasari/food-nutrition`](https://github.com/intanypurbasari/food-nutrition) (lisensi MIT), dengan tag Medical Guard diturunkan dari kadar natrium (≥400 mg), gula (≥15 g), lemak jenuh (≥5 g), metode olahan, dan alergen.
  - Untuk memperbarui dari sumber TKPI: `python tools/seeder/import_tkpi.py`.
- `vendors.csv`: 30 vendor **sintetis** (data demo untuk pengembangan lokal, bukan tempat makan sungguhan) di pusat Semarang. Tidak dimuat di produksi: warung produksi berasal dari Google Maps, GrabFood, CSV, dan OSM. Seeder penuh hanya untuk database lokal; di produksi pakai `--only-foods` atau `--only-recipes`.
- `menus.csv` & `menu_components.csv`: menu terverifikasi demo; gizi dihitung seeder dari komponen `food_items`.
- `menus_manual.csv`: menu contoh tanpa komponen (jalur "unverified").
- `recipes.csv`: 47 resep hemat anak kos (langkah masak, biaya, gizi, tag Medical Guard) untuk *Mode Tanggal Tua*. Biaya dan gizi adalah **estimasi** porsi satu kali makan, bukan hasil hitung TKPI. `cargo run -p seeder -- --only-recipes` memperbarui resep saja (upsert per judul) tanpa menyentuh vendor, menu, atau pengguna.
- `tips.csv`: artikel singkat edukasi gizi & kondisi medis.

Jalankan: `cargo run -p seeder` (opsi `--dir`, `--database-url`); idempoten, menjalankan migrasi dulu, juga membuat akun demo.

## Quick Food Scan vocabulary (388 labels)

| Tier | Source | Nutrition |
|---|---|---|
| 43 base foods | `food_items.csv` (`yolo_label` column) | TKPI / hand-checked |
| 166 curated dishes | `scan_dishes.csv` + `tools/food-detector/dish_prompts.py` | **estimates** of typical values (4p+4c+9f kcal), not TKPI; always confirmed by the user |
| 25 well-known TKPI dishes + 154 ingredients | `tkpi_dish_labels.csv` (generated), `ingredient_prompts.py` | official TKPI row of the same name |

`python tools/food-detector/build_vocab.py` rebuilds `models/text_embeddings.npz` and `tkpi_dish_labels.csv`;
`cargo run -p seeder -- --only-foods` loads the food table without touching vendors, menus or users.
Adding a food needs no training: prompts, a `food_items` row, and a rebuild.

Scoring calibration (`tools/food-detector/tune.py`): a few generic labels (mixed salads, mixed fried snacks) score
moderately on almost every plate and steal the top spot. The mean score a label gets on photos where it is wrong is
measured and subtracted (centered, strength 0.15), and `dish_prompts.LABEL_PRIOR` adds a small popularity prior so
near-identical noodle dishes resolve to the more common one. The result is baked into the `bias` array of
`text_embeddings.npz`; `server.py` needs no per-label code. On 183 dish photos (calibration evaluated
leave-one-class-out) top-1 went 29.0% to 32.8%, and on 8 mie goreng photos the dish became first choice in 4 of 8
through the API (0 of 5 before). Mie goreng prompts and priors were written while looking at those photos, so that
figure is partly in-sample; mie ayam is still not recognised (0 of 5). `NEG_MARGIN` in `server.py` was set so empty
answers on food (6.0%) and detections on 16 non-food photos (37.5%) did not get worse (that set includes a food-stall
photo, so read it as relative). `dump_image_embeddings.py` / `dump_plain.py` cache image embeddings so these
experiments run offline in seconds.

Measured zero-shot accuracy (`tools/food-detector/evaluate.py`; photos from Hugging Face
`rzyuanda/indonesian_food_v2` (173 photos, 23 dish classes) and `SunnyAgarwal4274/Food_and_Vegetables` (192 photos, 32 classes),
used only for evaluation and not redistributed):

| Photos | top-1 | top-5 candidates |
|---|---|---|
| Indonesian dishes | 29% | 59% |
| Vegetables and fruit | 68% | 89% |

Dish accuracy is modest, which is why every result is labelled an estimate, shows the runner-up candidates
and a search box ("Bukan ini?"), and must be confirmed before it is saved.
