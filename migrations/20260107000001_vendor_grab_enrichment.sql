-- Unify GrabFood catalogue data with Google Maps / manual / OSM vendors so a restaurant
-- present on both Google Maps and GrabFood stays a single vendor row enriched with Grab's
-- real cover photo, live menu items, dish photos, and exact prices.

ALTER TABLE vendors
  DROP CONSTRAINT IF EXISTS vendors_source_check,
  ADD CONSTRAINT vendors_source_check CHECK (source IN ('manual', 'osm', 'csv', 'google', 'grab'));

ALTER TABLE vendors
  ADD COLUMN IF NOT EXISTS grab_merchant_id TEXT;

CREATE UNIQUE INDEX IF NOT EXISTS vendors_grab_merchant_id_idx
  ON vendors (grab_merchant_id)
  WHERE grab_merchant_id IS NOT NULL;

ALTER TABLE menus
  ADD COLUMN IF NOT EXISTS grab_item_id TEXT;

CREATE UNIQUE INDEX IF NOT EXISTS menus_vendor_grab_item_idx
  ON menus (vendor_id, grab_item_id)
  WHERE grab_item_id IS NOT NULL;
