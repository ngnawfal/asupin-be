-- Asupin initial schema (plan §3, plus recommendation_requests from §8.1)
CREATE EXTENSION IF NOT EXISTS postgis;
CREATE EXTENSION IF NOT EXISTS pg_trgm;

-- 3.1 Accounts
CREATE TABLE users (
  id               UUID PRIMARY KEY,
  email            TEXT NOT NULL,
  password_hash    TEXT,                      -- NULL when Google-only
  google_sub       TEXT UNIQUE,
  display_name     TEXT,
  timezone         TEXT NOT NULL DEFAULT 'Asia/Jakarta',
  consent_training BOOLEAN NOT NULL DEFAULT false,
  created_at       TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX users_email_lower_key ON users (lower(email));

CREATE TABLE refresh_tokens (
  id          UUID PRIMARY KEY,
  user_id     UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  token_hash  TEXT NOT NULL UNIQUE,
  expires_at  TIMESTAMPTZ NOT NULL,
  revoked_at  TIMESTAMPTZ,
  created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX refresh_tokens_user_idx ON refresh_tokens(user_id);

-- 3.2 Nutrition profile
CREATE TYPE gender AS ENUM ('male','female');
CREATE TYPE activity_level AS ENUM ('sedentary','light','moderate','active','very_active');
CREATE TYPE goal AS ENUM ('cutting','maintain','bulking');

CREATE TABLE nutri_profiles (
  user_id               UUID PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
  height_cm             REAL NOT NULL,
  weight_kg             REAL NOT NULL,
  birth_date            DATE NOT NULL,        -- age is derived on demand
  gender                gender NOT NULL,
  activity_level        activity_level NOT NULL,
  goal                  goal NOT NULL DEFAULT 'maintain',
  daily_budget_idr      BIGINT NOT NULL DEFAULT 30000,
  other_conditions_note TEXT,
  computed_age          SMALLINT NOT NULL,    -- age used for the stored targets (detects birthdays)
  bmr_kcal              INT NOT NULL,
  tdee_kcal             INT NOT NULL,
  target_kcal           INT NOT NULL,
  target_carbs_g        INT NOT NULL,
  target_protein_g      INT NOT NULL,
  target_fat_g          INT NOT NULL,
  updated_at            TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE weight_history (
  id          UUID PRIMARY KEY,
  user_id     UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  weight_kg   REAL NOT NULL,
  recorded_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX weight_history_user_idx ON weight_history(user_id, recorded_at DESC);

-- 3.3 Medical Guard
CREATE TABLE medical_conditions (code TEXT PRIMARY KEY, label TEXT NOT NULL, sort_order INT NOT NULL DEFAULT 0);
CREATE TABLE allergens          (code TEXT PRIMARY KEY, label TEXT NOT NULL, sort_order INT NOT NULL DEFAULT 0);
CREATE TABLE user_conditions (
  user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  condition_code TEXT NOT NULL REFERENCES medical_conditions(code),
  PRIMARY KEY (user_id, condition_code)
);
CREATE TABLE user_allergies (
  user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  allergen_code TEXT NOT NULL REFERENCES allergens(code),
  PRIMARY KEY (user_id, allergen_code)
);
CREATE TABLE food_tags (code TEXT PRIMARY KEY, label TEXT NOT NULL);

CREATE TYPE guard_action AS ENUM ('exclude','penalize','warn');
CREATE TABLE guard_rules (
  id             SERIAL PRIMARY KEY,
  condition_code TEXT REFERENCES medical_conditions(code),
  allergen_code  TEXT REFERENCES allergens(code),
  tag_code       TEXT NOT NULL REFERENCES food_tags(code),
  action         guard_action NOT NULL,
  penalty        REAL NOT NULL DEFAULT 0,
  rule_key       TEXT NOT NULL,
  message_id     TEXT NOT NULL,
  CHECK (condition_code IS NOT NULL OR allergen_code IS NOT NULL),
  -- allergies are always hard excludes (plan §6)
  CHECK (allergen_code IS NULL OR action = 'exclude')
);

-- 3.4 Nutrition reference (TKPI)
CREATE TABLE food_items (
  id                UUID PRIMARY KEY,
  name              TEXT NOT NULL,
  tkpi_code         TEXT,
  yolo_label        TEXT UNIQUE,
  default_portion_g REAL NOT NULL,
  kcal_per_100g     REAL NOT NULL,
  protein_per_100g  REAL NOT NULL,
  carbs_per_100g    REAL NOT NULL,
  fat_per_100g      REAL NOT NULL
);
CREATE UNIQUE INDEX food_items_name_key ON food_items (lower(name));
CREATE TABLE food_item_tags (
  food_item_id UUID NOT NULL REFERENCES food_items(id) ON DELETE CASCADE,
  tag_code TEXT NOT NULL REFERENCES food_tags(code),
  PRIMARY KEY (food_item_id, tag_code)
);

-- 3.5 LokaMakan
CREATE TYPE vendor_type AS ENUM ('warteg','penyetan','warung_makan','katering','lainnya');
CREATE TABLE vendors (
  id         UUID PRIMARY KEY,
  name       TEXT NOT NULL,
  type       vendor_type NOT NULL,
  location   GEOGRAPHY(Point, 4326) NOT NULL,
  address    TEXT,
  open_hours JSONB,                        -- {"mon":[["07:00","21:00"]], ...}; NULL = always open
  photo_url  TEXT,
  verified   BOOLEAN NOT NULL DEFAULT false,
  created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX vendors_location_gix ON vendors USING GIST(location);
CREATE INDEX vendors_name_trgm ON vendors USING GIN(name gin_trgm_ops);

CREATE TABLE menus (
  id           UUID PRIMARY KEY,
  vendor_id    UUID NOT NULL REFERENCES vendors(id) ON DELETE CASCADE,
  name         TEXT NOT NULL,
  price_idr    BIGINT NOT NULL CHECK (price_idr >= 0),
  calories     INT NOT NULL,
  protein_g    REAL NOT NULL,
  carbs_g      REAL NOT NULL,
  fat_g        REAL NOT NULL,
  photo_url    TEXT,
  is_available BOOLEAN NOT NULL DEFAULT true,
  updated_at   TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX menus_vendor_price_idx ON menus(vendor_id, price_idr);
CREATE INDEX menus_name_trgm ON menus USING GIN(name gin_trgm_ops);
CREATE TABLE menu_components (
  menu_id      UUID NOT NULL REFERENCES menus(id) ON DELETE CASCADE,
  food_item_id UUID NOT NULL REFERENCES food_items(id),
  grams        REAL NOT NULL,
  PRIMARY KEY (menu_id, food_item_id)
);

-- 3.6 Home recipes (Survival Mode)
CREATE TABLE recipes (
  id                UUID PRIMARY KEY,
  title             TEXT NOT NULL,
  cost_idr          BIGINT NOT NULL CHECK (cost_idr >= 0),
  calories          INT NOT NULL,
  protein_g         REAL NOT NULL,
  carbs_g           REAL NOT NULL,
  fat_g             REAL NOT NULL,
  needs_rice_cooker BOOLEAN NOT NULL DEFAULT false,
  suitable_slots    TEXT[] NOT NULL DEFAULT '{Pagi,Siang,Malam}',
  steps             JSONB
);
CREATE TABLE recipe_tags (
  recipe_id UUID NOT NULL REFERENCES recipes(id) ON DELETE CASCADE,
  tag_code  TEXT NOT NULL REFERENCES food_tags(code),
  PRIMARY KEY (recipe_id, tag_code)
);

-- 3.8 Scan AI (before food_logs: logs reference scans)
CREATE TABLE food_scans (
  id             UUID PRIMARY KEY,
  user_id        UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  image_key      TEXT NOT NULL,
  model_version  TEXT NOT NULL,
  raw_detections JSONB NOT NULL,
  result         JSONB NOT NULL,
  corrections    JSONB,                    -- user corrections, kept for retraining
  confirmed      BOOLEAN NOT NULL DEFAULT false,
  created_at     TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX food_scans_user_idx ON food_scans(user_id, created_at DESC);

-- 8.1 Recommendation requests
CREATE TABLE recommendation_requests (
  id              UUID PRIMARY KEY,
  user_id         UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  budget_idr      BIGINT NOT NULL,
  location        GEOGRAPHY(Point, 4326) NOT NULL,
  meal_slot       TEXT NOT NULL,
  result_menu_ids UUID[] NOT NULL,
  chosen_menu_id  UUID,
  created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX recommendation_requests_user_idx ON recommendation_requests(user_id, created_at DESC);

-- 3.7 Dual tracker
CREATE TYPE log_source AS ENUM ('manual','menu','scan','plan');
CREATE TABLE food_logs (
  id                UUID PRIMARY KEY,
  user_id           UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  eaten_at          TIMESTAMPTZ NOT NULL,
  local_date        DATE NOT NULL,
  source            log_source NOT NULL,
  menu_id           UUID REFERENCES menus(id) ON DELETE SET NULL,
  scan_id           UUID REFERENCES food_scans(id) ON DELETE SET NULL,
  recommendation_id UUID REFERENCES recommendation_requests(id) ON DELETE SET NULL,
  title             TEXT NOT NULL,
  price_idr         BIGINT NOT NULL DEFAULT 0,
  calories          INT NOT NULL,
  protein_g         REAL NOT NULL,
  carbs_g           REAL NOT NULL,
  fat_g             REAL NOT NULL,
  created_at        TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX food_logs_user_date_idx ON food_logs(user_id, local_date);

-- 3.9 Survival plans
CREATE TABLE survival_plans (
  id                   UUID PRIMARY KEY,
  user_id              UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  remaining_budget_idr BIGINT NOT NULL,
  days_count           INT NOT NULL,
  has_rice_cooker      BOOLEAN NOT NULL,
  plan                 JSONB NOT NULL,
  created_at           TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX survival_plans_user_idx ON survival_plans(user_id, created_at DESC);

-- 3.10 Education
CREATE TABLE tips (
  id                  UUID PRIMARY KEY,
  category            TEXT NOT NULL,
  title               TEXT NOT NULL,
  body_md             TEXT NOT NULL,
  read_seconds        INT NOT NULL DEFAULT 30,
  relevant_conditions TEXT[] NOT NULL DEFAULT '{}',
  relevant_goals      TEXT[] NOT NULL DEFAULT '{}',
  published_at        TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX tips_title_key ON tips(title);
CREATE TABLE tip_bookmarks (
  user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  tip_id  UUID NOT NULL REFERENCES tips(id) ON DELETE CASCADE,
  created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  PRIMARY KEY (user_id, tip_id)
);

-- 3.11 Meal reminders
CREATE TABLE meal_reminders (
  id         UUID PRIMARY KEY,
  user_id    UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  slot       TEXT NOT NULL CHECK (slot IN ('Pagi','Siang','Malam')),
  local_time TIME NOT NULL,
  enabled    BOOLEAN NOT NULL DEFAULT true,
  UNIQUE (user_id, slot)
);
