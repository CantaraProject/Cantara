-- Whether somebody has shown that the account's e-mail address is theirs.
-- Anybody can register with anybody's address, so an account without that may
-- have been made by a stranger, and is emptied of what a stranger could get in
-- with before its address opens it to somebody a provider vouches for.
ALTER TABLE users ADD COLUMN email_verified boolean NOT NULL DEFAULT false;

-- The administrator from the environment, and whoever a provider of the whole
-- server has vouched for already. What an organisation's own provider says
-- (`t:…`) counts only on a server with one organisation, which is not known
-- here.
UPDATE users u SET email_verified = true
 WHERE u.is_server_admin
    OR EXISTS (SELECT 1 FROM oidc_identities i
                WHERE i.user_uuid = u.uuid AND i.provider NOT LIKE 't:%');
