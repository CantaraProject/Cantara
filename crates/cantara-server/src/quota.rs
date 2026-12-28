//! How much may be kept: for one shared presentation, and for an organisation.
//!
//! Handing over what a presentation shows takes no more than its control link
//! where that is allowed, so there has to be an end to it. What an organisation
//! keeps is limited only where whoever runs the server says so.

use uuid::Uuid;

use crate::error::{AppError, AppResult};
use crate::state::AppState;

/// What a file handed over counts at least, so that empty ones come to an end
/// as well.
const LEAST: u64 = 64 * 1024;

fn signed(bytes: u64) -> i64 {
    i64::try_from(bytes).unwrap_or(i64::MAX)
}

/// How much may still be handed over for a presentation.
pub async fn left_for_session(state: &AppState, session: Uuid) -> AppResult<u64> {
    let handed_over: i64 = sqlx::query_scalar("SELECT media_bytes FROM sessions WHERE uuid = $1")
        .bind(session)
        .fetch_one(&state.db)
        .await?;
    let left = state
        .config
        .max_shared_bytes
        .saturating_sub(handed_over.unsigned_abs());
    if left < LEAST {
        return Err(AppError::QuotaExceeded);
    }
    Ok(left)
}

/// Counts a file handed over for a presentation, or refuses it.
pub async fn count_for_session(state: &AppState, session: Uuid, size: u64) -> AppResult<()> {
    let counted = sqlx::query(
        "UPDATE sessions SET media_bytes = media_bytes + $2
          WHERE uuid = $1 AND media_bytes <= $3 - $2",
    )
    .bind(session)
    .bind(signed(size.max(LEAST)))
    .bind(signed(state.config.max_shared_bytes))
    .execute(&state.db)
    .await?;
    if counted.rows_affected() == 0 {
        return Err(AppError::QuotaExceeded);
    }
    Ok(())
}

/// Refuses content an organisation has no room for. Content it has already
/// takes none. Several uploads at the same time may each still fit and exceed
/// it together, by no more than themselves.
pub async fn check_tenant(
    state: &AppState,
    tenant: Uuid,
    sha256: &str,
    size: u64,
) -> AppResult<()> {
    let Some(most) = state.config.max_tenant_bytes else {
        return Ok(());
    };
    let (used, there): (i64, bool) = sqlx::query_as(
        "WITH kept AS (
            SELECT v.sha256 FROM item_versions v JOIN items i ON i.uuid = v.item_uuid
             WHERE i.tenant_uuid = $1
            UNION
            SELECT m.sha256 FROM session_media m JOIN sessions s ON s.uuid = m.session_uuid
             WHERE s.tenant_uuid = $1
            UNION
            SELECT v.package_sha256 FROM settings_versions v
              JOIN settings_entries e ON e.uuid = v.entry_uuid
             WHERE e.tenant_uuid = $1 AND v.package_sha256 IS NOT NULL)
         SELECT COALESCE(sum(b.size), 0)::bigint, COALESCE(bool_or(b.sha256 = $2), false)
           FROM blobs b JOIN kept USING (sha256)",
    )
    .bind(tenant)
    .bind(sha256)
    .fetch_one(&state.db)
    .await?;
    if !there && used.unsigned_abs().saturating_add(size) > most {
        return Err(AppError::QuotaExceeded);
    }
    Ok(())
}
