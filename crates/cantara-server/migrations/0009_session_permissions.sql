-- Which running order a presentation belongs to, so that whoever opens the
-- running order finds the presentation.
ALTER TABLE sessions ADD COLUMN selection_uuid uuid REFERENCES selections ON DELETE SET NULL;
CREATE INDEX sessions_selection ON sessions (selection_uuid) WHERE selection_uuid IS NOT NULL;

-- What members may do with a presentation. Without a session it is the
-- tenant's default, copied to a presentation when it is opened. Without a user
-- and a group it is for every member.
CREATE TABLE session_permissions (
    uuid         uuid PRIMARY KEY,
    tenant_uuid  uuid NOT NULL REFERENCES tenants ON DELETE CASCADE,
    session_uuid uuid REFERENCES sessions ON DELETE CASCADE,
    user_uuid    uuid REFERENCES users ON DELETE CASCADE,
    group_uuid   uuid REFERENCES groups ON DELETE CASCADE,
    access       text NOT NULL CHECK (access IN ('watch', 'team', 'control')),
    CHECK (user_uuid IS NULL OR group_uuid IS NULL)
);
CREATE INDEX session_permissions_session ON session_permissions (session_uuid);
CREATE INDEX session_permissions_tenant ON session_permissions (tenant_uuid) WHERE session_uuid IS NULL;
