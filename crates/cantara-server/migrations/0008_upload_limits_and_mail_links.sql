-- How large a file of each kind may be in an organisation, where its
-- administrators have said so. A kind without a row has the server's default,
-- see `src/upload_limits.rs`.
CREATE TABLE tenant_upload_limits (
    tenant_uuid uuid NOT NULL REFERENCES tenants ON DELETE CASCADE,
    kind        text NOT NULL,
    bytes       bigint NOT NULL CHECK (bytes > 0),
    PRIMARY KEY (tenant_uuid, kind)
);

-- Accounts asked for on a server that sends mail. The account is made once
-- somebody has opened the link sent to its address, so that whoever asks
-- learns nothing about who has one already.
CREATE TABLE pending_accounts (
    token_hash    text PRIMARY KEY,
    email         text NOT NULL,
    display_name  text NOT NULL,
    password_hash text NOT NULL,
    next          text NOT NULL,
    expires_at    timestamptz NOT NULL
);

-- Links to set a new password with. Used once.
CREATE TABLE password_resets (
    token_hash text PRIMARY KEY,
    user_uuid  uuid NOT NULL REFERENCES users ON DELETE CASCADE,
    -- Whether it was sent to the account's address, and so shows whose it is.
    mailed     boolean NOT NULL,
    expires_at timestamptz NOT NULL
);
