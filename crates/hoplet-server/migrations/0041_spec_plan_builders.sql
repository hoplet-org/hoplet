-- Store the immutable machine IDs resolved at plan time alongside the named spec.
ALTER TABLE spec_plans ADD COLUMN builders_json TEXT NOT NULL DEFAULT '{}'
    CHECK (json_valid(builders_json));
