-- Activity sessions for Strava-like GPS run/walk/cycle recording and nutrition-surplus balance.

CREATE TABLE IF NOT EXISTS activity_sessions (
    id                  UUID PRIMARY KEY,
    user_id             UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    local_date          DATE NOT NULL,
    activity_type       TEXT NOT NULL CHECK (activity_type IN ('run', 'jog', 'brisk_walk', 'walk', 'cycle', 'workout')),
    source              TEXT NOT NULL DEFAULT 'gps' CHECK (source IN ('gps', 'manual', 'strava')),
    title               TEXT NOT NULL,
    started_at          TIMESTAMPTZ NOT NULL,
    ended_at            TIMESTAMPTZ NOT NULL,
    duration_sec        INT NOT NULL CHECK (duration_sec >= 0),
    moving_sec          INT NOT NULL CHECK (moving_sec >= 0),
    distance_m          DOUBLE PRECISION NOT NULL DEFAULT 0 CHECK (distance_m >= 0),
    elevation_gain_m    DOUBLE PRECISION NOT NULL DEFAULT 0 CHECK (elevation_gain_m >= 0),
    avg_pace_sec_per_km DOUBLE PRECISION,
    avg_speed_kmh       DOUBLE PRECISION,
    calories_burned     INT NOT NULL CHECK (calories_burned >= 0),
    route_points        JSONB NOT NULL DEFAULT '[]'::jsonb,
    splits              JSONB NOT NULL DEFAULT '[]'::jsonb,
    location_label      TEXT,
    notes               TEXT,
    created_at          TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS idx_activity_sessions_user_date
    ON activity_sessions (user_id, local_date DESC, started_at DESC);
