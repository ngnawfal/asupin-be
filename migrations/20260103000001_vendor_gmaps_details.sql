-- Extra Google Maps facts for imported venues, so the app can show a real place card
-- (photo, rating, price range, category) next to the navigation link.
-- All nullable: OSM and hand-entered vendors keep working untouched.

ALTER TABLE vendors
  ADD COLUMN rating        NUMERIC(2,1) CHECK (rating >= 0 AND rating <= 5),
  ADD COLUMN reviews_count INT CHECK (reviews_count >= 0),
  ADD COLUMN price_range   TEXT,
  ADD COLUMN category      TEXT,
  ADD COLUMN description   TEXT;
