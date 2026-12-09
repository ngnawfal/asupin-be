-- Long-term evolving AI companion memory per user (auto-deleted with account via ON DELETE CASCADE).
CREATE TABLE ai_user_memory (
  user_id            UUID PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
  preferred_name     TEXT,
  communication_tone TEXT,
  personality_notes  TEXT NOT NULL DEFAULT '',
  food_preferences   JSONB NOT NULL DEFAULT '[]'::jsonb,
  food_dislikes      JSONB NOT NULL DEFAULT '[]'::jsonb,
  lifestyle_notes    JSONB NOT NULL DEFAULT '[]'::jsonb,
  emotional_context  TEXT NOT NULL DEFAULT '',
  summary            TEXT NOT NULL DEFAULT '',
  turn_count         INTEGER NOT NULL DEFAULT 0,
  updated_at         TIMESTAMPTZ NOT NULL DEFAULT now()
);
