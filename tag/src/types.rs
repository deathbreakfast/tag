//! DTO contracts for the tag service / server function boundary.
//!
//! These types are the stable wire shapes between [`crate::tag`] CRUD (or the
//! `tag-app` server functions that call it) and UI callers; they intentionally hide
//! the generated Valence model types.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// The key tag names are unique on: `name` trimmed and lowercased.
///
/// `" Ops "`, `"ops"` and `"OPS"` all normalize to `"ops"`, so only one of
/// them can exist in the catalog.
#[must_use]
pub fn normalize_name_key(name: &str) -> String {
    name.trim().to_lowercase()
}

/// Lifecycle state of a tag. Archived tags are hidden from list and search by
/// default but keep their name, so the name stays taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TagStatus {
    /// Visible in list and search.
    Active,
    /// Hidden from list and search unless asked for.
    Archived,
}

impl TagStatus {
    /// The value stored in the `status` column.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Archived => "archived",
        }
    }

    /// Read a stored `status`; a missing or unknown value counts as active.
    #[must_use]
    pub fn from_stored(value: Option<&str>) -> Self {
        match value {
            Some("archived") => Self::Archived,
            _ => Self::Active,
        }
    }
}

/// Input for creating a new tag.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TagCreateInput {
    /// Display name of the tag.
    pub name: String,
    /// Optional taxonomy/category grouping.
    pub taxonomy: Option<String>,
    /// Optional free-text description.
    pub description: Option<String>,
}

/// Partial update for an existing tag; only `Some` fields are applied.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TagUpdateInput {
    /// New display name, if changed.
    pub name: Option<String>,
    /// New taxonomy/category grouping, if changed.
    pub taxonomy: Option<String>,
    /// New free-text description, if changed.
    pub description: Option<String>,
}

/// Tag row shape used in list views (list/table/picker).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TagRowDto {
    /// Bare Valence record id (no table prefix).
    pub id: String,
    /// Display name of the tag.
    pub name: String,
    /// Optional taxonomy/category grouping.
    pub taxonomy: Option<String>,
    /// Optional free-text description.
    pub description: Option<String>,
    /// Human-readable owner label (`"you"`, a user id, or `"owner"` as a fallback).
    pub owner_display: String,
    /// Last-updated timestamp.
    pub updated_at: DateTime<Utc>,
    /// Whether the tag is archived.
    pub archived: bool,
}

/// Full tag row shape used on the detail page.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TagDetailDto {
    /// Bare Valence record id (no table prefix).
    pub id: String,
    /// Display name of the tag.
    pub name: String,
    /// Optional taxonomy/category grouping.
    pub taxonomy: Option<String>,
    /// Optional free-text description.
    pub description: Option<String>,
    /// Human-readable owner label (`"you"`, a user id, or `"owner"` as a fallback).
    pub owner_display: String,
    /// Creation timestamp.
    pub created_at: DateTime<Utc>,
    /// Last-updated timestamp.
    pub updated_at: DateTime<Utc>,
    /// Whether the tag is archived.
    pub archived: bool,
}

#[cfg(test)]
mod tests {
    use super::TagStatus;

    #[test]
    fn missing_or_unknown_status_reads_as_active() {
        assert_eq!(TagStatus::from_stored(None), TagStatus::Active);
        assert_eq!(TagStatus::from_stored(Some("bogus")), TagStatus::Active);
        assert_eq!(
            TagStatus::from_stored(Some("archived")),
            TagStatus::Archived
        );
        assert_eq!(TagStatus::Archived.as_str(), "archived");
    }
}
