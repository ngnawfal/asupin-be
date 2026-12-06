-- Broader coverage: vendors discovered automatically (OpenStreetMap) or imported (CSV) arrive as
-- unverified candidates with ESTIMATED menus composed from our own nutrition table.
ALTER TABLE vendors
  ADD COLUMN source     TEXT NOT NULL DEFAULT 'manual' CHECK (source IN ('manual','osm','csv')),
  ADD COLUMN source_ref TEXT,          -- e.g. 'node/123456' (OSM) or a Google kgmid/place id (CSV)
  ADD COLUMN maps_url   TEXT;          -- direct Google Maps link when the source provides one
CREATE UNIQUE INDEX vendors_source_ref_key ON vendors (source, source_ref) WHERE source_ref IS NOT NULL;

-- Estimated menus: composition and price are a guess for the vendor's type, never verified.
ALTER TABLE menus ADD COLUMN is_estimate BOOLEAN NOT NULL DEFAULT false;

-- Which map cells were already discovered, so one area triggers at most one fetch per period.
CREATE TABLE area_syncs (
  cell_key     TEXT PRIMARY KEY,
  lat          DOUBLE PRECISION NOT NULL,
  lng          DOUBLE PRECISION NOT NULL,
  source       TEXT NOT NULL,
  vendors_found INT NOT NULL DEFAULT 0,
  ok           BOOLEAN NOT NULL,
  synced_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
  fresh_until  TIMESTAMPTZ NOT NULL
);
