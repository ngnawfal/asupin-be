-- Persistent AI assistant chat history per user (auto-deleted with account via ON DELETE CASCADE).
CREATE TABLE ai_chat_messages (
  id         UUID PRIMARY KEY,
  user_id    UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  role       TEXT NOT NULL CHECK (role IN ('user', 'assistant')),
  content    TEXT NOT NULL,
  response   JSONB,
  created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX ai_chat_messages_user_idx ON ai_chat_messages (user_id, created_at DESC);
