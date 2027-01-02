//! What a Cantara server and its clients say to one another.
//!
//! Every request body and every answer of the server's HTTP API is a type in
//! this crate, and so is every message on a shared presentation's socket. The
//! server serialises them, the desktop program and the browser build
//! deserialise them, and because both sides are compiled from the same
//! definitions they cannot drift apart. The OpenAPI document the server
//! publishes is generated from these types as well (feature `openapi`).
//!
//! Nothing here *does* anything: no I/O, no validation beyond what serde does.
//! The one exception is [`song_identity`], the text of a tag both sides have to
//! agree on to the letter.
//! See `docs/specs/0008-server-version.md` for what the API is for.

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub mod song_identity;

/// Where the API lives on a server. Every path below is relative to this.
pub const API_PREFIX: &str = "/api/v1";

/// The cookie a browser session is kept in.
pub const SESSION_COOKIE: &str = "cantara_session";

/// The client id the desktop program presents in the authorisation flow.
pub const DESKTOP_CLIENT_ID: &str = "cantara-desktop";

// ── Errors ───────────────────────────────────────────────────────────────────

/// What every failed request answers with, whatever its status code.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ApiError {
    /// A stable, machine-readable reason — `not_found`, `version_conflict`.
    pub code: String,
    /// The same, for a person.
    pub message: String,
    /// For a `version_conflict`: the version the item has now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_version: Option<Uuid>,
}

// ── The server ───────────────────────────────────────────────────────────────

/// What anybody may ask a server before logging in: `GET /info`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ServerInfo {
    /// The name the operator gave this server.
    pub name: String,
    /// The version of `cantara-server`.
    pub version: String,
    /// Whether this server serves one organisation only. Clients hide the
    /// choice of tenant then.
    pub single_tenant: bool,
    /// Whether people may create an account without an invitation.
    pub registration_open: bool,
    /// Whether accounts with a password exist on this server at all.
    pub password_login: bool,
    /// The OpenID Connect providers one can log in with.
    pub oidc_providers: Vec<OidcProviderInfo>,
    /// Whether presentations may be shared through this server. An operator
    /// may switch it off; clients then do not offer it.
    #[serde(default = "yes")]
    pub sharing_enabled: bool,
}

fn yes() -> bool {
    true
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct OidcProviderInfo {
    pub id: String,
    pub name: String,
}

// ── Users and logging in ─────────────────────────────────────────────────────

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RegisterRequest {
    pub email: String,
    pub password: String,
    pub display_name: String,
    /// The token of an invitation. With one, an account can be created even
    /// where registration is closed — for the address the invitation names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invitation: Option<String>,
}

/// A person, as far as anybody else needs to know.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct UserInfo {
    pub uuid: Uuid,
    pub email: String,
    pub display_name: String,
    /// May create tenants and see every one of them. The account set up from
    /// the server's environment is one.
    pub is_server_admin: bool,
}

/// A person named as the author of something.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct UserRef {
    pub uuid: Uuid,
    pub display_name: String,
}

/// `GET /me`: who is logged in, and where they belong.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct Me {
    pub user: UserInfo,
    pub tenants: Vec<TenantMembership>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TenantMembership {
    pub tenant: TenantInfo,
    /// Member of the tenant's `admins` group.
    pub is_admin: bool,
    pub groups: Vec<GroupRef>,
}

/// `POST /auth/token`: the end of the authorisation flow a desktop program
/// goes through — the code it was handed, and the verifier only it knows.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TokenRequest {
    pub code: String,
    pub code_verifier: String,
    pub redirect_uri: String,
    /// What the token is to be called in the list of the user's tokens —
    /// usually the name of the computer.
    #[serde(default)]
    pub device_name: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TokenResponse {
    /// Sent as `Authorization: Bearer …` from now on. Shown once.
    pub access_token: String,
    pub user: UserInfo,
}

/// `POST /auth/device`: a device without a browser of its own asks to be
/// logged in (RFC 8628). It shows the user code and the address; the user
/// types the code in on a phone or a computer.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct DeviceAuthorizationRequest {
    pub client_id: String,
    #[serde(default)]
    pub device_name: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct DeviceAuthorization {
    /// What the device polls with. Secret.
    pub device_code: String,
    /// What the user types in — `WDJB-MJHT`.
    pub user_code: String,
    /// Where they type it in.
    pub verification_uri: String,
    /// The same, with the code already filled in (for a QR code).
    pub verification_uri_complete: String,
    /// Seconds until the codes expire.
    pub expires_in: i64,
    /// Seconds to wait between two polls.
    pub interval: i64,
}

/// `POST /auth/device/token`: the device asks whether the user has said yes.
/// Until they have, the answer is an [`ApiError`] with the code
/// `authorization_pending` (or `slow_down`, `expired_token`,
/// `access_denied`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct DeviceTokenRequest {
    pub device_code: String,
}

/// One of the tokens a user has handed out to programs.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ApiTokenInfo {
    pub uuid: Uuid,
    pub name: String,
    pub created_at: DateTime<Utc>,
    pub last_used_at: Option<DateTime<Utc>>,
    pub expires_at: Option<DateTime<Utc>>,
}

// ── Tenants, groups, invitations ─────────────────────────────────────────────

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TenantInfo {
    pub uuid: Uuid,
    pub name: String,
    pub slug: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CreateTenant {
    pub name: String,
    pub slug: String,
}

/// How large a file of one kind may be in an organisation.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct UploadLimit {
    pub kind: ItemKind,
    /// What the organisation's administrators chose; without it the default
    /// holds.
    pub bytes: Option<u64>,
    pub default_bytes: u64,
    /// The most that can be chosen on this server.
    pub most_bytes: u64,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SaveUploadLimit {
    pub kind: ItemKind,
    /// `null` goes back to the default.
    pub bytes: Option<u64>,
}

/// An account on the server, as whoever runs the server sees it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct AccountInfo {
    pub user: UserInfo,
    /// Kept out: it cannot log in, and every login of it has ended.
    pub disabled: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct UpdateAccount {
    pub disabled: bool,
}

/// A link to set a new password with, to be passed on. Valid for a day, once.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PasswordLink {
    pub link: String,
    pub expires_at: DateTime<Utc>,
}

/// A member of a tenant.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct MemberInfo {
    pub user: UserInfo,
    pub is_admin: bool,
    pub joined_at: DateTime<Utc>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct GroupRef {
    pub uuid: Uuid,
    pub name: String,
    pub role: GroupRole,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct GroupInfo {
    pub uuid: Uuid,
    pub name: String,
    /// The `admins` group. It cannot be renamed or deleted.
    pub system: bool,
    pub member_count: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SaveGroup {
    pub name: String,
}

/// What somebody is in a group.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub enum GroupRole {
    #[default]
    Member,
    /// May invite people into the group and remove them from it.
    Manager,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct GroupMemberInfo {
    pub user: UserInfo,
    pub role: GroupRole,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SaveGroupMember {
    pub user: Uuid,
    #[serde(default)]
    pub role: GroupRole,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CreateInvitation {
    pub email: String,
    /// The group the invited person joins. Without one they only join the
    /// tenant — which only an admin may invite to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<Uuid>,
    #[serde(default)]
    pub role: GroupRole,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct InvitationInfo {
    pub uuid: Uuid,
    pub email: String,
    pub group: Option<GroupRef>,
    pub invited_by: Option<UserRef>,
    pub expires_at: DateTime<Utc>,
    /// The link to pass on. Only in the answer to creating the invitation —
    /// the server keeps nothing but a hash of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// Whether the server sent the link by e-mail itself.
    #[serde(default)]
    pub mailed: bool,
}

/// What an invitation link shows before it is accepted.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct InvitationPreview {
    pub tenant: TenantInfo,
    pub group: Option<String>,
    pub email: String,
    pub expires_at: DateTime<Utc>,
}

/// An OpenID Connect provider an organisation brings itself — its own
/// directory of people (a diocese's, a school's). Only admins see these.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct TenantOidcProvider {
    pub uuid: Uuid,
    /// Short, for the URL.
    pub slug: String,
    /// What the login page calls it.
    pub name: String,
    pub issuer: String,
    pub client_id: String,
    /// Whether a client secret is kept. The secret itself is never sent out.
    pub has_secret: bool,
    /// Whether somebody logging in through it becomes a member of the
    /// organisation, invited or not.
    pub auto_join: bool,
    /// The address to register with the provider.
    pub redirect_uri: String,
    /// Where the login through it starts.
    pub login_path: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SaveTenantOidcProvider {
    pub slug: String,
    pub name: String,
    pub issuer: String,
    pub client_id: String,
    /// Left out when changing a provider: the kept secret stays.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_secret: Option<String>,
    #[serde(default)]
    pub auto_join: bool,
}

// ── Permissions ──────────────────────────────────────────────────────────────

/// How far somebody may go with a resource. Each role includes the ones
/// before it.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub enum Role {
    Read,
    Write,
    /// May also say who else may read and write.
    Manage,
}

/// The kinds of resource permissions are given on.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub enum ResourceKind {
    Library,
    Selection,
    /// The tenant's designs and slide settings, as one collection. Its id is
    /// the tenant's.
    Settings,
    /// A presentation running on the server.
    Session,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(tag = "type", content = "uuid", rename_all = "snake_case")]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub enum Grantee {
    User(Uuid),
    Group(Uuid),
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct GrantInfo {
    pub uuid: Uuid,
    pub grantee: Grantee,
    /// The user's or group's name, for showing the list.
    pub grantee_name: String,
    pub role: Role,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CreateGrant {
    pub grantee: Grantee,
    pub role: Role,
}

// ── Libraries and their items ────────────────────────────────────────────────

/// A library: what a client shows as one repository.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LibraryInfo {
    pub uuid: Uuid,
    pub name: String,
    pub description: String,
    /// Counts up with every change to the library. See [`LibraryIndex`].
    pub revision: i64,
    pub item_count: i64,
    pub size_bytes: i64,
    /// What the asking user may do with it.
    pub role: Role,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SaveLibrary {
    pub name: String,
    #[serde(default)]
    pub description: String,
}

/// What a file is, in the terms Cantara presents it in.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub enum ItemKind {
    Song,
    Image,
    Video,
    Pdf,
    /// A PowerPoint or OpenDocument presentation.
    Presentation,
    Markdown,
    /// The text of a translation of the Bible.
    Bible,
    /// Also what a kind is read as that this version does not know yet.
    #[serde(other)]
    Other,
}

impl ItemKind {
    /// Every kind there is a file for.
    pub const KNOWN: [ItemKind; 7] = [
        ItemKind::Song,
        ItemKind::Image,
        ItemKind::Video,
        ItemKind::Pdf,
        ItemKind::Presentation,
        ItemKind::Markdown,
        ItemKind::Bible,
    ];

    /// What a file name promises. Mirrors `SourceFileType::of` in the
    /// program, which a server cannot depend on; a test there keeps the two
    /// in step.
    pub fn of(file_name: &str) -> ItemKind {
        let lower = file_name.to_lowercase();
        const SUFFIXES: &[(&str, ItemKind)] = &[
            (".song.yml", ItemKind::Song),
            (".song.yaml", ItemKind::Song),
            (".song", ItemKind::Song),
            (".ccli", ItemKind::Song),
            (".sng", ItemKind::Song),
            (".png", ItemKind::Image),
            (".jpg", ItemKind::Image),
            (".jpeg", ItemKind::Image),
            (".pdf", ItemKind::Pdf),
            (".pptx", ItemKind::Presentation),
            (".ppsx", ItemKind::Presentation),
            (".pptm", ItemKind::Presentation),
            (".ppsm", ItemKind::Presentation),
            (".potx", ItemKind::Presentation),
            (".odp", ItemKind::Presentation),
            (".otp", ItemKind::Presentation),
            (".md", ItemKind::Markdown),
            (".mp4", ItemKind::Video),
            (".m4v", ItemKind::Video),
            (".webm", ItemKind::Video),
            (".ogv", ItemKind::Video),
            (".mov", ItemKind::Video),
            (".bible.json", ItemKind::Bible),
            (".osis.xml", ItemKind::Bible),
            (".osis", ItemKind::Bible),
            (".usfm.zip", ItemKind::Bible),
            ("_usfm.zip", ItemKind::Bible),
            (".usfm", ItemKind::Bible),
            (".sfm", ItemKind::Bible),
        ];
        SUFFIXES
            .iter()
            .find(|(suffix, _)| lower.ends_with(suffix))
            .map(|(_, kind)| *kind)
            .unwrap_or(ItemKind::Other)
    }

    /// Whether the content is text a person edits, whose metadata the server
    /// reads out of it.
    pub fn is_text(self) -> bool {
        matches!(self, ItemKind::Song | ItemKind::Markdown)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            ItemKind::Song => "song",
            ItemKind::Image => "image",
            ItemKind::Video => "video",
            ItemKind::Pdf => "pdf",
            ItemKind::Presentation => "presentation",
            ItemKind::Markdown => "markdown",
            ItemKind::Bible => "bible",
            ItemKind::Other => "other",
        }
    }

    pub fn parse(value: &str) -> ItemKind {
        match value {
            "song" => ItemKind::Song,
            "image" => ItemKind::Image,
            "video" => ItemKind::Video,
            "pdf" => ItemKind::Pdf,
            "presentation" => ItemKind::Presentation,
            "markdown" => ItemKind::Markdown,
            "bible" => ItemKind::Bible,
            _ => ItemKind::Other,
        }
    }
}

/// One item as the index lists it: enough to decide whether the cached copy
/// is current, and to fetch it when it is not.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct IndexEntry {
    /// The item, across all its versions. A song's `uuid` tag.
    pub lineage: Uuid,
    /// The current version. Never reused: whatever is cached under this id is
    /// exactly what the server has under it.
    pub version: Uuid,
    /// Where the item sits in the library — `Lieder/Amazing Grace.song`.
    pub relative_path: String,
    pub file_name: String,
    pub title: String,
    pub kind: ItemKind,
    pub size: i64,
    pub sha256: String,
    pub md5: String,
    /// The library revision this entry last changed in.
    pub revision: i64,
    pub updated_at: DateTime<Utc>,
}

/// `GET /tenants/{t}/libraries/{l}/index[?since=n]`.
///
/// Asked without `since`, it lists every item and `complete` is true. Asked
/// with the revision a client last saw, it lists only what changed since and
/// what was removed since; a client applies that to what it has. A server that
/// cannot answer incrementally (the revision is too old) answers completely.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LibraryIndex {
    pub library: Uuid,
    pub revision: i64,
    pub complete: bool,
    pub entries: Vec<IndexEntry>,
    /// Lineages removed since `since`.
    pub removed: Vec<Uuid>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct VersionInfo {
    pub uuid: Uuid,
    pub lineage: Uuid,
    pub relative_path: String,
    pub file_name: String,
    pub kind: ItemKind,
    pub size: i64,
    pub sha256: String,
    pub md5: String,
    pub title: String,
    /// The song's tags, where the item is a song.
    pub tags: BTreeMap<String, String>,
    pub created_by: Option<UserRef>,
    pub created_at: DateTime<Utc>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ItemInfo {
    pub lineage: Uuid,
    pub library: Uuid,
    pub current: VersionInfo,
    pub deleted: bool,
}

/// What storing a file did.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub enum StoreOutcome {
    /// A new item.
    Created,
    /// A new version of an item that was there.
    NewVersion,
    /// The content is the one the item already has; nothing was written.
    Unchanged,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct StoredItem {
    pub outcome: StoreOutcome,
    pub item: ItemInfo,
    /// Another item of the library with the very same content, if there is
    /// one. Reported rather than merged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub possible_duplicate_of: Option<Uuid>,
}

/// `POST /tenants/{t}/libraries/{l}/import`: a whole repository as a ZIP.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ImportReport {
    pub created: usize,
    pub new_versions: usize,
    pub unchanged: usize,
    /// Files in the archive Cantara does not read.
    pub skipped: Vec<String>,
    /// Pairs of paths with identical content.
    pub possible_duplicates: Vec<(String, String)>,
}

// ── Designs and slide settings ───────────────────────────────────────────────

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub enum SettingsKind {
    /// A `PresentationDesign`.
    Design,
    /// A `SongSlideSettings`.
    SlideSettings,
}

impl SettingsKind {
    pub fn as_str(self) -> &'static str {
        match self {
            SettingsKind::Design => "design",
            SettingsKind::SlideSettings => "slide_settings",
        }
    }
}

/// A design or a slide division the tenant shares.
///
/// The body is what the program serialises the setting as. The server does
/// not look inside it, so a newer program's fields survive an older server.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SettingsEntry {
    pub lineage: Uuid,
    pub version: Uuid,
    pub kind: SettingsKind,
    pub name: String,
    #[cfg_attr(feature = "openapi", schema(value_type = Object))]
    pub body: serde_json::Value,
    pub updated_at: DateTime<Utc>,
    pub updated_by: Option<UserRef>,
    /// Whether the design was stored with its package — the
    /// `.cantara-design.zip` with its fonts and background picture — which
    /// `GET …/package` hands out.
    #[serde(default)]
    pub has_package: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SaveSettings {
    pub name: String,
    #[cfg_attr(feature = "openapi", schema(value_type = Object))]
    pub body: serde_json::Value,
    /// The version this edit started from. A save that names a version the
    /// entry has since moved on from is refused with `version_conflict`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_version: Option<Uuid>,
}

// ── Saved selections ─────────────────────────────────────────────────────────

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SelectionSummary {
    pub uuid: Uuid,
    pub name: String,
    /// The day of the service, where the selection is for one.
    pub date: Option<NaiveDate>,
    pub note: String,
    pub owner: UserRef,
    pub updated_at: DateTime<Utc>,
    pub item_count: usize,
    /// What the asking user may do with it.
    pub role: Role,
    /// The presentations of it that are running, the newest first — also the
    /// ones the asking user may not join, so that they see it has begun.
    #[serde(default)]
    pub running: Vec<RunningSession>,
}

/// A saved running order.
///
/// The manifest is the `selection.json` of a `.cantara.zip` (format
/// `cantara.selection`), whose items may name a server item by `lineage` and
/// `item_version` instead of by a file in an archive.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SelectionDetail {
    pub summary: SelectionSummary,
    #[cfg_attr(feature = "openapi", schema(value_type = Object))]
    pub manifest: serde_json::Value,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SaveSelection {
    pub name: String,
    #[serde(default)]
    pub date: Option<NaiveDate>,
    #[serde(default)]
    pub note: String,
    #[cfg_attr(feature = "openapi", schema(value_type = Object))]
    pub manifest: serde_json::Value,
}

// ── Presentations running on the server ──────────────────────────────────────

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct CreateSession {
    pub name: String,
    /// Whether somebody holding the control link may control without logging
    /// in. Off by default.
    #[serde(default)]
    pub anonymous_control: bool,
    /// The running order that is presented, where it is one of the tenant's.
    #[serde(default)]
    pub selection: Option<Uuid>,
    /// Which members may do what. The tenant's defaults where nothing is said.
    #[serde(default)]
    pub permissions: Option<Vec<SessionPermission>>,
}

/// What can be changed about a session that is open.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct UpdateSession {
    /// The running order it belongs to; `null` for none.
    pub selection: Option<Uuid>,
}

/// Whom a [`SessionPermission`] is for.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(tag = "type", content = "uuid", rename_all = "snake_case")]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub enum SessionGrantee {
    /// Every member of the tenant.
    Everyone,
    User(Uuid),
    Group(Uuid),
}

/// What somebody may do with a session. Whoever is named more than once — as
/// a member, in a group, as one of everybody — may do the most of it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SessionPermission {
    pub grantee: SessionGrantee,
    /// The member's or group's name, for showing the list. Not read by the
    /// server.
    #[serde(default)]
    pub grantee_name: String,
    pub access: SessionAccess,
}

/// A presentation that is running, as a running order names it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct RunningSession {
    pub session: Uuid,
    pub name: String,
    pub owner: UserRef,
    /// What the asking user may do with it, and nothing where they may not
    /// even watch.
    #[serde(default)]
    pub access: Option<SessionAccess>,
    /// The address for members, where the asking user may use it. See
    /// [`SessionInfo::member_link`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub member_link: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SessionInfo {
    pub uuid: Uuid,
    pub name: String,
    pub owner: UserRef,
    pub created_at: DateTime<Utc>,
    pub revision: i64,
    /// Whether anybody has put a presentation into it yet.
    pub running: bool,
    pub anonymous_control: bool,
    pub viewers: usize,
    /// What the asking user may do: `read` watches, `write` controls,
    /// `manage` may also share and end it.
    pub role: Role,
    /// The links to pass on. Only for somebody who may share the session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub watch_link: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub control_link: Option<String>,
    /// The address for members. It opens the session to whoever is logged in
    /// and may join, and lets them do what their permission says; to anybody
    /// else it leads nowhere.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub member_link: Option<String>,
    /// What the asking user may do.
    #[serde(default)]
    pub access: SessionAccess,
    /// The running order it belongs to.
    #[serde(default)]
    pub selection: Option<Uuid>,
}

/// What somebody may do with a session, each including what is before it.
///
/// The team view shows more of the presentation than the room sees, but the
/// server does not look into what it passes on: a watcher's program is sent
/// the same. `Team` decides what is offered to somebody, not what a program
/// written for the purpose could find out.
#[derive(
    Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash,
)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub enum SessionAccess {
    #[default]
    Watch,
    /// Follow the presentation in the team view.
    Team,
    Control,
}

/// `GET /links/{token}`: what a session link leads to.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SessionLink {
    pub session: Uuid,
    pub name: String,
    pub access: SessionAccess,
    /// Whether the holder has to log in before connecting.
    pub login_required: bool,
}

/// The query naming one picture or document of a shared presentation:
/// `GET`/`PUT /sessions/{session}/media?path=…`. The path is the one the
/// presentation's slides name it by — on the presenting computer, a file
/// path — and is only a key; nothing is read from it on the server.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema, utoipa::IntoParams))]
pub struct SessionMediaQuery {
    pub path: String,
    /// A session link, for a viewer who is not logged in.
    #[serde(default)]
    pub link: Option<String>,
}

/// Names a file of a library on the server as one the presentation shows, for
/// a program that plays it from there and does not have it itself.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct SessionMediaFromLibrary {
    /// What the slides call it.
    pub path: String,
    /// Which version of which item it is.
    pub version: Uuid,
}

/// The pictures, documents and videos a presentation's state names, by the
/// paths its slides use. What has to travel with a shared presentation for a viewer on
/// another device to see what the room sees.
pub fn media_paths(state: &serde_json::Value) -> Vec<String> {
    fn walk(value: &serde_json::Value, found: &mut Vec<String>) {
        match value {
            serde_json::Value::Object(map) => {
                for (key, value) in map {
                    // A page shown as a picture carries the page as a
                    // fragment — `handout.pdf#page=2`,
                    // `service.pptx#page=2&step=1` — and the document is what
                    // travels. A name may have a `#` in it, too.
                    if matches!(key.as_str(), "picture_path" | "pdf_path" | "video_path")
                        && let Some(path) = value
                            .as_str()
                            .map(|path| path.rsplit_once("#page=").map_or(path, |(file, _)| file))
                        && !path.is_empty()
                    {
                        if !found.iter().any(|known| known == path) {
                            found.push(path.to_string());
                        }
                    // A design's background picture is a source file, named
                    // by the `path` inside it. Left out, a viewer saw the
                    // slides on the design's plain colour.
                    } else if key == "background_image"
                        && let Some(path) = value.get("path").and_then(serde_json::Value::as_str)
                        && !path.is_empty()
                    {
                        if !found.iter().any(|known| known == path) {
                            found.push(path.to_string());
                        }
                    } else {
                        walk(value, found);
                    }
                }
            }
            serde_json::Value::Array(items) => items.iter().for_each(|item| walk(item, found)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    walk(state, &mut found);
    found
}

/// Whether a path names a video — which a viewer plays from the server as it
/// streams rather than fetching it whole.
pub fn is_video(path: &str) -> bool {
    ItemKind::of(path) == ItemKind::Video
}

/// What the server sends on a session's socket.
///
/// The state is the program's `RunningPresentation`, serialised; the server
/// keeps it as JSON and never reads inside it. A client that connects is sent
/// the whole of it once, and every change after that as the top-level fields
/// that changed — moving to the next slide is a `position` of a few bytes, not
/// the service with all its slides again.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SessionServerMessage {
    /// Everything there is, on connecting and whenever a client asks.
    Snapshot {
        revision: i64,
        /// `None` while nothing has been presented yet.
        state: Option<serde_json::Value>,
        access: SessionAccess,
    },
    /// The fields of the state that changed, as of `revision`.
    Patch {
        revision: i64,
        changes: serde_json::Map<String, serde_json::Value>,
    },
    /// How many are connected.
    Viewers { count: usize },
    /// The presentation was ended. The socket closes after this.
    Ended,
    /// A message of the client's that was refused.
    Error { message: String },
}

/// What a client sends on a session's socket. Only a client that may control
/// the session is listened to; a watcher's messages are refused.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SessionClientMessage {
    /// A whole new state — starting the presentation, or replacing it.
    Replace { state: serde_json::Value },
    /// Some top-level fields of the state, changed.
    Patch {
        changes: serde_json::Map<String, serde_json::Value>,
    },
    /// Send the whole state again.
    Resync,
    /// End the presentation for everybody.
    End,
}

/// The fields of `next` that differ from `previous`, at the top level.
///
/// What a client sends as a [`SessionClientMessage::Patch`]; what the server
/// and every other client apply with [`apply_patch`]. A field that is absent in
/// `next` is sent as `null`.
pub fn diff_top_level(
    previous: &serde_json::Value,
    next: &serde_json::Value,
) -> serde_json::Map<String, serde_json::Value> {
    let mut changes = serde_json::Map::new();
    let (Some(previous), Some(next)) = (previous.as_object(), next.as_object()) else {
        return changes;
    };
    for (key, value) in next {
        if previous.get(key) != Some(value) {
            changes.insert(key.clone(), value.clone());
        }
    }
    for key in previous.keys() {
        if !next.contains_key(key) {
            changes.insert(key.clone(), serde_json::Value::Null);
        }
    }
    changes
}

/// Applies a patch made by [`diff_top_level`].
pub fn apply_patch(
    state: &mut serde_json::Value,
    changes: &serde_json::Map<String, serde_json::Value>,
) {
    if !state.is_object() {
        *state = serde_json::Value::Object(serde_json::Map::new());
    }
    if let Some(object) = state.as_object_mut() {
        for (key, value) in changes {
            object.insert(key.clone(), value.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_patch_carries_only_what_changed_and_restores_the_whole() {
        let before = json!({ "presentation": [1, 2, 3], "position": { "chapter": 0 }, "is_black_screen": false });
        let after = json!({ "presentation": [1, 2, 3], "position": { "chapter": 1 }, "is_black_screen": false });

        let changes = diff_top_level(&before, &after);
        assert_eq!(changes.len(), 1);
        assert_eq!(changes["position"], json!({ "chapter": 1 }));

        let mut applied = before.clone();
        apply_patch(&mut applied, &changes);
        assert_eq!(applied, after);
    }

    #[test]
    fn kinds_follow_the_suffix_ignoring_case() {
        assert_eq!(ItemKind::of("Amazing Grace.song.yml"), ItemKind::Song);
        assert_eq!(ItemKind::of("LIED.CCLI"), ItemKind::Song);
        assert_eq!(ItemKind::of("Grosser Gott.SNG"), ItemKind::Song);
        assert_eq!(ItemKind::of("Banner.PNG"), ItemKind::Image);
        assert_eq!(ItemKind::of("notes.txt"), ItemKind::Other);
        assert_eq!(ItemKind::parse(ItemKind::Video.as_str()), ItemKind::Video);
    }

    #[test]
    fn the_media_of_a_presentation_are_found_wherever_they_are() {
        let state = json!({
            "presentation": [
                { "slides": [ { "content": { "SimplePicture": { "picture_path": "/a/b.png" } } },
                              { "content": { "SimplePicture": { "picture_path": "/c.pdf#page=4" } } } ] },
                { "slides": [ { "content": { "PdfPage": { "pdf_path": "/c.pdf", "page_number": 2 } } },
                              { "content": { "PdfPage": { "pdf_path": "/c.pdf", "page_number": 3 } } } ] },
                { "slides": [ { "content": { "Video": { "video_path": "/d.mp4", "autostart": true } } } ] }
            ],
            "position": null
        });
        assert_eq!(
            media_paths(&state),
            vec![
                "/a/b.png".to_string(),
                "/c.pdf".to_string(),
                "/d.mp4".to_string()
            ]
        );
        assert!(is_video("/d.mp4"));
        assert!(!is_video("/c.pdf"));
    }

    /// A shared presentation that left its designs' pictures behind showed
    /// viewers the slides on the design's plain colour, while the room saw the
    /// picture — the chapter's own design and a view's alike.
    #[test]
    fn a_designs_background_picture_travels_with_the_presentation() {
        let picture = |path: &str| json!({ "name": "Wall", "path": path, "file_type": "Image", "md5_hash": null, "relative_path": null });
        let design = |background: serde_json::Value| json!({ "presentation_design_settings": { "Template": { "background_image": background } } });
        let state = json!({
            "presentation": [
                { "slides": [ { "content": { "SimplePicture": { "picture_path": "/a/b.png" } } } ],
                  "presentation_design_option": design(picture("/home/me/Wall.jpg")),
                  "view_slides": { "0000": { "design": design(picture("/home/me/Phones.png")) } } },
                { "slides": [],
                  "presentation_design_option": design(picture("/home/me/Wall.jpg")) },
                { "slides": [],
                  "presentation_design_option": design(serde_json::Value::Null) }
            ]
        });
        // Each once; the order is that of the keys, which is not the point.
        let mut found = media_paths(&state);
        found.sort();
        assert_eq!(
            found,
            vec!["/a/b.png", "/home/me/Phones.png", "/home/me/Wall.jpg"]
        );
    }

    #[test]
    fn messages_are_tagged_by_type() {
        let message = SessionClientMessage::Patch {
            changes: serde_json::Map::new(),
        };
        let text = serde_json::to_string(&message).unwrap();
        assert_eq!(text, r#"{"type":"patch","changes":{}}"#);
    }

    /// Every step of a page is a slide of its own, and the file they are all
    /// from travels once.
    #[test]
    fn a_presentation_travels_once_and_without_its_pages() {
        let slide =
            |path: &str| json!({ "content": { "SimplePicture": { "picture_path": path } } });
        let state = json!({ "presentation": [ { "slides": [
            slide("/a/Harvest #2.pptx#page=1"),
            slide("/a/Harvest #2.pptx#page=2&step=1"),
            slide("/a/b.odp#page=1"),
        ] } ] });
        assert_eq!(media_paths(&state), vec!["/a/Harvest #2.pptx", "/a/b.odp"]);
    }
}
