-- QuickAV library schema, version 5: every profile has an emoji as its picture (decision
-- Q-STATE-3). Existing profiles are given a random one from the default set by the
-- migration code.
ALTER TABLE profiles ADD COLUMN emoji TEXT NOT NULL DEFAULT '';
