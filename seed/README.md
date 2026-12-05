# Seed data (demo)
Data sintetis tapi masuk akal untuk demo Asupin; BUKAN data survei/TKPI resmi (kode TKPI hanya ilustratif). Pusat area: -6.9825, 110.4093 (Semarang); vendor dalam radius ±2,5 km.
- `food_items.csv`: name,tkpi_code,yolo_label,default_portion_g,kcal/protein/carbs/fat_per_100g,tags (`;`, kode `food_tags`)
- `vendors.csv`: name,type,lat,lng,address,open_from,open_to,verified (jam buka sama setiap hari)
- `menus.csv`: vendor_name,name,price_idr,available; gizi dihitung seeder dari `menu_components.csv` (vendor_name,menu_name,food_item_name,grams)
- `menus_manual.csv`: vendor_name,name,price_idr,calories,protein_g,carbs_g,fat_g (tanpa komponen → jalur "unverified")
- `recipes.csv`: title,cost_idr,calories,protein_g,carbs_g,fat_g,needs_rice_cooker,suitable_slots (`;` Pagi|Siang|Malam),tags,steps (`|`)
- `tips.csv`: category,title,body_md,read_seconds,relevant_conditions (`;`),relevant_goals (`;`)
Jalankan: `cargo run -p seeder` (opsi `--dir`, `--database-url`); idempoten, menjalankan migrasi dulu, juga membuat akun demo.
