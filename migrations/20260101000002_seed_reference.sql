-- Reference data for Medical Guard (plan §4 register-options, §6 seed rules)
INSERT INTO medical_conditions (code, label, sort_order) VALUES
  ('gerd','Maag / GERD',1),
  ('diabetes','Diabetes',2),
  ('hypertension','Darah tinggi (hipertensi)',3),
  ('high_cholesterol','Kolesterol tinggi',4),
  ('gout','Asam urat',5);

INSERT INTO allergens (code, label, sort_order) VALUES
  ('peanut','Kacang',1),
  ('seafood','Seafood',2),
  ('egg','Telur',3),
  ('milk','Susu',4);

INSERT INTO food_tags (code, label) VALUES
  ('spicy','Pedas'),
  ('acidic','Asam'),
  ('fried','Digoreng'),
  ('high_sodium','Tinggi natrium'),
  ('high_sugar','Tinggi gula'),
  ('refined_carb','Karbohidrat olahan'),
  ('high_saturated_fat','Tinggi lemak jenuh'),
  ('high_purine','Tinggi purin'),
  ('contains_peanut','Mengandung kacang'),
  ('contains_seafood','Mengandung seafood'),
  ('contains_egg','Mengandung telur'),
  ('contains_milk','Mengandung susu'),
  ('home_cook','Masak sendiri');

INSERT INTO guard_rules (condition_code, allergen_code, tag_code, action, penalty, rule_key, message_id) VALUES
  ('gerd', NULL, 'spicy',        'penalize', 0.6, 'avoid_spicy',        'Pedas dapat memicu asam lambung naik. Pilih yang tidak pedas.'),
  ('gerd', NULL, 'acidic',       'penalize', 0.5, 'avoid_high_acid',    'Makanan asam dapat memicu gejala maag.'),
  ('gerd', NULL, 'fried',        'penalize', 0.2, 'limit_fried',        'Gorengan memperlambat pengosongan lambung; batasi porsinya.'),
  ('diabetes', NULL, 'high_sugar',   'exclude',  0,   'avoid_high_sugar',   'Tinggi gula, sebaiknya dihindari untuk diabetes.'),
  ('diabetes', NULL, 'refined_carb', 'penalize', 0.3, 'limit_refined_carb', 'Karbohidrat olahan menaikkan gula darah dengan cepat.'),
  ('hypertension', NULL, 'high_sodium', 'penalize', 0.5, 'limit_sodium',    'Kadar garam tinggi, kurang baik untuk tekanan darah.'),
  ('high_cholesterol', NULL, 'fried', 'penalize', 0.4, 'avoid_fried_chol', 'Gorengan menambah lemak jenuh; kurang baik untuk kolesterol.'),
  ('high_cholesterol', NULL, 'high_saturated_fat', 'penalize', 0.5, 'limit_saturated_fat', 'Tinggi lemak jenuh, batasi untuk kolesterol tinggi.'),
  ('gout', NULL, 'high_purine',  'penalize', 0.6, 'limit_purine',       'Tinggi purin (jeroan, emping, seafood) dapat memicu asam urat.'),
  (NULL, 'peanut',  'contains_peanut',  'exclude', 0, 'exclude_peanut',  'Mengandung kacang — tidak aman untuk alergimu.'),
  (NULL, 'seafood', 'contains_seafood', 'exclude', 0, 'exclude_seafood', 'Mengandung seafood — tidak aman untuk alergimu.'),
  (NULL, 'egg',     'contains_egg',     'exclude', 0, 'exclude_egg',     'Mengandung telur — tidak aman untuk alergimu.'),
  (NULL, 'milk',    'contains_milk',    'exclude', 0, 'exclude_milk',    'Mengandung susu — tidak aman untuk alergimu.');
