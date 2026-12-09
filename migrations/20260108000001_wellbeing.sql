-- Mood / stress check-ins (digital wellbeing). Deleted with the account via ON DELETE CASCADE.
CREATE TABLE mood_checkins (
  id         UUID PRIMARY KEY,
  user_id    UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  local_date DATE NOT NULL,
  mood       SMALLINT NOT NULL CHECK (mood BETWEEN 1 AND 5),   -- 1 = very low, 5 = very good
  stress     SMALLINT CHECK (stress BETWEEN 1 AND 5),          -- 1 = calm, 5 = very stressed
  note       TEXT CHECK (char_length(note) <= 200),
  created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX mood_checkins_user_date_idx ON mood_checkins (user_id, local_date DESC, created_at DESC);

-- Web Push subscriptions for meal reminders (one row per browser endpoint).
CREATE TABLE push_subscriptions (
  id         UUID PRIMARY KEY,
  user_id    UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  endpoint   TEXT NOT NULL UNIQUE,
  p256dh     TEXT NOT NULL,
  auth       TEXT NOT NULL,
  created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX push_subscriptions_user_idx ON push_subscriptions (user_id);
