//! DTO mapping and ownership helpers for catalog CRUD.

use valence::ownership::OwnershipService;
use valence::Valence;

use crate::generated::Tag;
use crate::privacy_policies::{acting_user_id, ownership_names};
use crate::types::{TagDetailDto, TagRowDto, TagStatus};

use super::TagError;

/// The user the caller acts for: a signed-in user, or an active service user's owner.
/// `None` for System and for service users Lepton does not resolve to an owner.
pub(super) async fn caller_user_id(v: &Valence) -> Option<String> {
    acting_user_id(v.actor(), v).await
}

/// Owner label for a tag row: `you` when `caller` (from [`caller_user_id`]) owns it,
/// the owner id otherwise, and `owner` when there is no caller or no ownership row.
pub(super) async fn owner_display(tag_id: &str, caller: Option<&str>, v: &Valence) -> String {
    let Some(caller) = caller else {
        return "owner".to_string();
    };
    let bare = valence::ownership::normalize_record_id_for_ownership(tag_id);
    let Ok(Some(row)) = OwnershipService::get_ownership_json("tag", &bare, v).await else {
        return "owner".to_string();
    };
    if ownership_names(&row, caller) {
        return "you".to_string();
    }
    row.get("owner_id").and_then(|x| x.as_str()).map_or_else(
        || "owner".to_string(),
        valence::ownership::normalize_record_id_for_ownership,
    )
}

pub(super) fn is_archived(tag: &Tag) -> bool {
    TagStatus::from_stored(tag.status().map(String::as_str)) == TagStatus::Archived
}

pub(super) fn record_id_str(tag: &Tag) -> String {
    tag.id()
        .and_then(|r| valence::extract_id_from_record(r).ok())
        .unwrap_or_default()
}

pub(super) fn to_row_dto(tag: &Tag, owner_display: String) -> TagRowDto {
    TagRowDto {
        id: record_id_str(tag),
        name: tag.name().clone(),
        taxonomy: tag.taxonomy().cloned(),
        description: tag.description().cloned(),
        owner_display,
        updated_at: *tag.updated_at(),
        archived: is_archived(tag),
    }
}

pub(super) fn to_detail_dto(tag: &Tag, owner_display: String) -> TagDetailDto {
    TagDetailDto {
        id: record_id_str(tag),
        name: tag.name().clone(),
        taxonomy: tag.taxonomy().cloned(),
        description: tag.description().cloned(),
        owner_display,
        created_at: *tag.created_at(),
        updated_at: *tag.updated_at(),
        archived: is_archived(tag),
    }
}

pub(super) fn to_detail_dto_with_id(tag: &Tag, id: &str, owner_display: String) -> TagDetailDto {
    let mut dto = to_detail_dto(tag, owner_display);
    if dto.id.is_empty() {
        dto.id = id.to_string();
    }
    dto
}

/// Refuse the write unless the caller, or the owner an active service user acts for,
/// owns the tag. System and unresolved service users fall through to Valence's
/// privacy check, which decides for them.
pub(super) async fn ensure_caller_owns_tag(
    id: &str,
    operation: &'static str,
    v: &Valence,
) -> Result<(), TagError> {
    let Some(user_id) = caller_user_id(v).await else {
        return Ok(());
    };
    let bare = valence::ownership::normalize_record_id_for_ownership(id);
    let ownership = OwnershipService::get_ownership_json("tag", &bare, v)
        .await
        .map_err(|e| TagError::service(operation, e))?
        .ok_or_else(|| TagError::access_denied("tag::TAG_DATA_OWNER"))?;
    if ownership_names(&ownership, &user_id) {
        Ok(())
    } else {
        Err(TagError::access_denied("tag::TAG_DATA_OWNER"))
    }
}
