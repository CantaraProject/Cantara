-- Tokens of programs end when they are not used, as browser sessions do. The
-- ones there are get half a year from now; each use moves that on, see
-- `auth::user_of_token`.
UPDATE auth_tokens SET expires_at = now() + interval '180 days'
 WHERE kind = 'api' AND expires_at IS NULL;
ALTER TABLE auth_tokens ALTER COLUMN expires_at SET NOT NULL;
