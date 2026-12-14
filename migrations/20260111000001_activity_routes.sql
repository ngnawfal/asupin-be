-- Saved user-drawn running/walking/cycling routes for Route Builder & live GPS guide overlay.

CREATE TABLE IF NOT EXISTS activity_routes (
    id              UUID PRIMARY KEY,
    user_id         UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name            TEXT NOT NULL,
    activity_type   TEXT NOT NULL CHECK (activity_type IN ('run', 'jog', 'brisk_walk', 'walk', 'cycle', 'workout')),
    routing_mode    TEXT NOT NULL DEFAULT 'road' CHECK (routing_mode IN ('road', 'freehand')),
    distance_m      DOUBLE PRECISION NOT NULL DEFAULT 0 CHECK (distance_m >= 0),
    estimated_sec   INT NOT NULL DEFAULT 0 CHECK (estimated_sec >= 0),
    estimated_kcal  INT NOT NULL DEFAULT 0 CHECK (estimated_kcal >= 0),
    waypoints       JSONB NOT NULL DEFAULT '[]'::jsonb,
    route_points    JSONB NOT NULL DEFAULT '[]'::jsonb,
    location_label  TEXT,
    notes           TEXT,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_activity_routes_user_created
    ON activity_routes (user_id, created_at DESC);
