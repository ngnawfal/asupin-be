-- Waktu makan (pagi/siang/malam) and jenis makanan (berat/camilan) are two separate things.
-- NULL means "automatic": the client derives the slot from the clock and the kind from calories.
ALTER TABLE food_logs
  ADD COLUMN meal_slot TEXT CHECK (meal_slot IN ('pagi', 'siang', 'malam')),
  ADD COLUMN meal_kind TEXT CHECK (meal_kind IN ('berat', 'camilan'));
