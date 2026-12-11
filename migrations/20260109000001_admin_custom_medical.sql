-- Admin panel: roles and an audit trail of admin writes.
ALTER TABLE users
  ADD COLUMN role TEXT NOT NULL DEFAULT 'user' CHECK (role IN ('user', 'admin'));

CREATE TABLE admin_audit (
  id          BIGSERIAL PRIMARY KEY,
  admin_id    UUID REFERENCES users(id) ON DELETE SET NULL,
  admin_email TEXT,
  action      TEXT NOT NULL,
  target      TEXT,
  detail      JSONB NOT NULL DEFAULT '{}'::jsonb,
  created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX admin_audit_created_idx ON admin_audit (created_at DESC, id DESC);

-- Foods a user wants to avoid, typed in freely ("udang", "santan"). Normalised lowercase words,
-- matched against menu names and ingredient names.
CREATE TABLE user_avoid_foods (
  user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  keyword TEXT NOT NULL CHECK (char_length(keyword) BETWEEN 2 AND 30),
  PRIMARY KEY (user_id, keyword)
);

-- More conditions, mapped only to food tags the data already carries. Conservative: penalties
-- (lower rank + explanation), never hidden, because the advice is general.
INSERT INTO medical_conditions (code, label, sort_order) VALUES
  ('heart_disease', 'Penyakit jantung', 6),
  ('kidney_disease', 'Penyakit ginjal', 7),
  ('fatty_liver', 'Perlemakan hati', 8),
  ('ibs', 'Gangguan pencernaan (IBS)', 9),
  ('lactose_intolerance', 'Intoleransi laktosa', 10)
ON CONFLICT (code) DO NOTHING;

INSERT INTO guard_rules (condition_code, allergen_code, tag_code, action, penalty, rule_key, message_id) VALUES
  ('heart_disease', NULL, 'high_sodium', 'penalize', 0.5, 'limit_sodium_heart', 'Garam tinggi menambah beban jantung. Pilih yang tidak terlalu asin.'),
  ('heart_disease', NULL, 'high_saturated_fat', 'penalize', 0.5, 'limit_satfat_heart', 'Lemak jenuh tinggi kurang baik untuk kesehatan jantung.'),
  ('heart_disease', NULL, 'fried', 'penalize', 0.4, 'limit_fried_heart', 'Gorengan menambah lemak; batasi untuk kesehatan jantung.'),
  ('kidney_disease', NULL, 'high_sodium', 'penalize', 0.6, 'limit_sodium_kidney', 'Garam tinggi memperberat kerja ginjal. Ikuti batas dari doktermu.'),
  ('fatty_liver', NULL, 'fried', 'penalize', 0.4, 'limit_fried_liver', 'Gorengan menambah lemak; batasi untuk kesehatan hati.'),
  ('fatty_liver', NULL, 'high_sugar', 'penalize', 0.4, 'limit_sugar_liver', 'Gula tinggi dapat menambah lemak di hati.'),
  ('fatty_liver', NULL, 'high_saturated_fat', 'penalize', 0.4, 'limit_satfat_liver', 'Lemak jenuh tinggi kurang baik untuk kesehatan hati.'),
  ('ibs', NULL, 'spicy', 'penalize', 0.4, 'avoid_spicy_ibs', 'Pedas dapat memicu keluhan pencernaan.'),
  ('ibs', NULL, 'fried', 'penalize', 0.3, 'limit_fried_ibs', 'Gorengan lebih berat dicerna; batasi porsinya.'),
  ('lactose_intolerance', NULL, 'contains_milk', 'penalize', 0.6, 'limit_milk_lactose', 'Mengandung susu; dapat memicu kembung bila tidak tahan laktosa.');
