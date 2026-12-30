//! How large a file of each kind may be.
//!
//! An organisation's administrators say so for each kind, up to what this
//! server takes at all. Where they say nothing, text has a small limit and
//! everything else the server's own ([`Config::max_upload_bytes`]).
//!
//! Text has a bound of its own that nobody can lift: a song or a Markdown file
//! is read into memory to find its title and tags, and is parsed there.
//!
//! [`Config::max_upload_bytes`]: crate::config::Config::max_upload_bytes

use std::collections::HashMap;

use cantara_api::{ItemKind, SaveUploadLimit, UploadLimit};
use uuid::Uuid;

use crate::error::{AppError, AppResult};
use crate::state::AppState;

const MIB: u64 = 1024 * 1024;

/// What text may be where nobody has said otherwise.
const TEXT_DEFAULT: u64 = 5 * MIB;

/// The most that is ever read into memory as text.
pub const TEXT_MOST: u64 = 32 * MIB;

/// The most the organisation's administrators can allow for a kind.
pub fn most(state: &AppState, kind: ItemKind) -> u64 {
    let server = state.config.max_upload_bytes;
    if kind.is_text() {
        server.min(TEXT_MOST)
    } else {
        server
    }
}

fn default(state: &AppState, kind: ItemKind) -> u64 {
    let most = most(state, kind);
    if kind.is_text() {
        most.min(TEXT_DEFAULT)
    } else {
        most
    }
}

/// The limits in force in one organisation.
#[derive(Clone, Debug)]
pub struct Limits {
    kinds: HashMap<ItemKind, u64>,
    other: u64,
}

impl Limits {
    pub fn of(&self, kind: ItemKind) -> u64 {
        self.kinds.get(&kind).copied().unwrap_or(self.other)
    }

    /// The largest file of any kind.
    pub fn largest(&self) -> u64 {
        self.kinds.values().copied().max().unwrap_or(self.other)
    }

    /// Refuses a file that is too large for its kind.
    pub fn check(&self, kind: ItemKind, size: u64) -> AppResult<()> {
        let limit = self.of(kind);
        if size > limit {
            return Err(AppError::TooLargeFor { kind, limit });
        }
        Ok(())
    }
}

async fn chosen(state: &AppState, tenant: Uuid) -> AppResult<HashMap<ItemKind, u64>> {
    let rows: Vec<(String, i64)> =
        sqlx::query_as("SELECT kind, bytes FROM tenant_upload_limits WHERE tenant_uuid = $1")
            .bind(tenant)
            .fetch_all(&state.db)
            .await?;
    Ok(rows
        .into_iter()
        .map(|(kind, bytes)| (ItemKind::parse(&kind), bytes.unsigned_abs()))
        .collect())
}

/// What the organisation's files may be. The server's own limit wins where it
/// was lowered after an administrator chose theirs.
pub async fn of_tenant(state: &AppState, tenant: Uuid) -> AppResult<Limits> {
    let chosen = chosen(state, tenant).await?;
    Ok(Limits {
        kinds: ItemKind::KNOWN
            .into_iter()
            .map(|kind| {
                let limit = chosen
                    .get(&kind)
                    .map(|bytes| (*bytes).min(most(state, kind)))
                    .unwrap_or_else(|| default(state, kind));
                (kind, limit)
            })
            .collect(),
        other: state.config.max_upload_bytes,
    })
}

/// For the page the administrators set them on.
pub async fn describe(state: &AppState, tenant: Uuid) -> AppResult<Vec<UploadLimit>> {
    let chosen = chosen(state, tenant).await?;
    Ok(ItemKind::KNOWN
        .into_iter()
        .map(|kind| UploadLimit {
            kind,
            bytes: chosen.get(&kind).copied(),
            default_bytes: default(state, kind),
            most_bytes: most(state, kind),
        })
        .collect())
}

/// Sets the limits named, and leaves the others as they are.
pub async fn save(state: &AppState, tenant: Uuid, limits: &[SaveUploadLimit]) -> AppResult<()> {
    for limit in limits {
        if limit.kind == ItemKind::Other {
            return Err(AppError::BadRequest("unknown kind of file".to_string()));
        }
        let most = most(state, limit.kind);
        if limit.bytes.is_some_and(|bytes| bytes == 0 || bytes > most) {
            return Err(AppError::BadRequest(format!(
                "the limit for {} has to be between 1 and {most} bytes",
                limit.kind.as_str()
            )));
        }
    }
    let mut tx = state.db.begin().await?;
    for limit in limits {
        match limit.bytes {
            Some(bytes) => {
                sqlx::query(
                    "INSERT INTO tenant_upload_limits (tenant_uuid, kind, bytes) VALUES ($1, $2, $3)
                     ON CONFLICT (tenant_uuid, kind) DO UPDATE SET bytes = EXCLUDED.bytes",
                )
                .bind(tenant)
                .bind(limit.kind.as_str())
                .bind(i64::try_from(bytes).unwrap_or(i64::MAX))
                .execute(&mut *tx)
                .await?;
            }
            None => {
                sqlx::query(
                    "DELETE FROM tenant_upload_limits WHERE tenant_uuid = $1 AND kind = $2",
                )
                .bind(tenant)
                .bind(limit.kind.as_str())
                .execute(&mut *tx)
                .await?;
            }
        }
    }
    tx.commit().await?;
    Ok(())
}
