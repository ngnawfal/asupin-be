-- Tracks whether the user chose their daily budget, or is still on the Rp30.000 default.
-- Existing rows that differ from the default were obviously chosen.
ALTER TABLE nutri_profiles ADD COLUMN daily_budget_set BOOLEAN NOT NULL DEFAULT false;
UPDATE nutri_profiles SET daily_budget_set = true WHERE daily_budget_idr <> 30000;
