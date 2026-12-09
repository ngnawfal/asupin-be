-- Allow on-demand Google Maps discovery (`source = 'google'`) alongside manual, OSM, and CSV.
ALTER TABLE vendors
  DROP CONSTRAINT IF EXISTS vendors_source_check,
  ADD CONSTRAINT vendors_source_check CHECK (source IN ('manual', 'osm', 'csv', 'google'));
