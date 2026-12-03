//! Tag catalog CRUD (no product connection helpers).
//!
//! # Errors
//!
//! Fallible entry points return [`TagError`]: [`TagError::NotFound`] on update
//! of a missing id, [`TagError::DuplicateName`] when create or update would
//! reuse another tag's name, [`TagError::AccessDenied`] when ownership blocks
//! delete, and [`TagError::Service`] for Valence / history failures. `get` and
//! `get_by_name` use `Ok(None)` for absence. `tag-app` maps these into
//! `ServerFnError`.

mod helpers;

use chrono::Utc;
use uuid::Uuid;
use valence::{Model, Mutation, MutationKind, StringPredicate, Valence};

use crate::generated::Tag;
use crate::side_effects::TagHistoryWriter;
use crate::types::{
    normalize_name_key, TagCreateInput, TagDetailDto, TagRowDto, TagStatus, TagUpdateInput,
};

use super::TagError;
use helpers::{
    caller_user_id, ensure_caller_owns_tag, is_archived, owner_display, record_id_str,
    to_detail_dto_with_id, to_row_dto,
};

/// Create a new tag and write its `created` history row.
///
/// Returns [`TagError::DuplicateName`] when another tag has the same
/// [`normalize_name_key`], including when a concurrent create claims the name
/// first.
pub async fn create(input: TagCreateInput, v: &Valence) -> Result<TagDetailDto, TagError> {
    let now = Utc::now();
    let id = Uuid::new_v4().to_string();
    let name_key = normalize_name_key(&input.name);
    let tag = Tag::new(
        input.name,
        name_key.clone(),
        input.taxonomy,
        input.description,
        Some(TagStatus::Active.as_str().to_string()),
        now,
        now,
    )
    .map_err(|e| TagError::service("create", e))?;
    let created = Tag::upsert(&id, tag, v, valence::use_!(r"When **service** needs to persist work, we **save Tag** so the next step in that feature can continue with the latest values. People and services allowed for **service** use this data for that workflow—not as a general export of unrelated personal fields."))
        .await
        .map_err(|e| TagError::from_write("create", &name_key, e))?;
    let field_changes = crate::generated::TagFieldChanges::compute(None, Some(&created));
    let mutation = Mutation::new(
        MutationKind::Create,
        None,
        Some(created.clone()),
        field_changes,
        v,
    );
    TagHistoryWriter
        .on_mutation_with_tag_id(&mutation, Some(&id))
        .await
        .map_err(|e| TagError::service("create", e))?;
    let owner = owner_display(&id, caller_user_id(v).await.as_deref(), v).await;
    Ok(to_detail_dto_with_id(&created, &id, owner))
}

/// Apply a partial update to an existing tag and write per-field history rows
/// for whichever fields actually changed.
///
/// Renaming onto another tag's name returns [`TagError::DuplicateName`];
/// changing only the case of the tag's own name is allowed.
pub async fn update(
    id: &str,
    input: TagUpdateInput,
    v: &Valence,
) -> Result<TagDetailDto, TagError> {
    let before = Tag::get(id, v, valence::use_!(r"In **service**, we **load Tag** so the application can decide what to do next in this workflow. The result is used by **service** logic—not necessarily displayed on a page unless that feature’s UI shows it."))
        .await
        .map_err(|e| TagError::service("update", e))?
        .ok_or_else(|| TagError::not_found(id))?;
    let mut builder = before.get_mutable(v, valence::use_!(r"In **service**, we **update Tag Mutable** in place so saved changes apply on the next read. The same actors who can run **service** use the updated values; this step is not a silent copy to an external marketing system."));
    let mut name_key = before.name_key().clone();
    if let Some(name) = input.name {
        name_key = normalize_name_key(&name);
        builder = builder
            .set_name(name)
            .map_err(|e| TagError::service("update", e))?
            .set_name_key(name_key.clone())
            .map_err(|e| TagError::service("update", e))?;
    }
    if let Some(taxonomy) = input.taxonomy {
        builder = builder
            .set_taxonomy(taxonomy)
            .map_err(|e| TagError::service("update", e))?;
    }
    if let Some(description) = input.description {
        builder = builder
            .set_description(description)
            .map_err(|e| TagError::service("update", e))?;
    }
    builder = builder
        .set_updated_at(Utc::now())
        .map_err(|e| TagError::service("update", e))?;
    let updated = builder
        .commit()
        .await
        .map_err(|e| TagError::from_write("update", &name_key, e))?;
    let field_changes = crate::generated::TagFieldChanges::compute(Some(&before), Some(&updated));
    let mutation = Mutation::new(
        MutationKind::Update,
        Some(before),
        Some(updated.clone()),
        field_changes,
        v,
    );
    TagHistoryWriter
        .on_mutation_with_tag_id(&mutation, Some(id))
        .await
        .map_err(|e| TagError::service("update", e))?;
    let owner = owner_display(id, caller_user_id(v).await.as_deref(), v).await;
    Ok(to_detail_dto_with_id(&updated, id, owner))
}

/// Archive a tag: hide it from [`list`] and search, keep the row and its name.
///
/// Only the owner, an active service user acting for the owner, or System may
/// archive; others get [`TagError::AccessDenied`]. Writes a `status` history row. Archiving an
/// archived tag returns it unchanged with no history row.
pub async fn archive(id: &str, v: &Valence) -> Result<TagDetailDto, TagError> {
    set_status(id, TagStatus::Archived, "archive", v).await
}

/// Restore an archived tag to [`list`] and search. Same owner gate and history
/// behavior as [`archive`].
pub async fn unarchive(id: &str, v: &Valence) -> Result<TagDetailDto, TagError> {
    set_status(id, TagStatus::Active, "unarchive", v).await
}

async fn set_status(
    id: &str,
    status: TagStatus,
    operation: &'static str,
    v: &Valence,
) -> Result<TagDetailDto, TagError> {
    let before = Tag::get(id, v, valence::use_!(r"We load the tag you asked to archive or restore, to check that it exists and whether it is already in that state before changing it."))
        .await
        .map_err(|e| TagError::service(operation, e))?
        .ok_or_else(|| TagError::not_found(id))?;
    ensure_caller_owns_tag(id, operation, v).await?;
    if is_archived(&before) == (status == TagStatus::Archived) {
        let owner = owner_display(id, caller_user_id(v).await.as_deref(), v).await;
        return Ok(to_detail_dto_with_id(&before, id, owner));
    }
    let updated = before
        .get_mutable(v, valence::use_!(r"We save the tag's archived or active status when its owner archives or restores it, so it is hidden from or shown again in tag lists and search."))
        .set_status(status.as_str().to_string())
        .map_err(|e| TagError::service(operation, e))?
        .set_updated_at(Utc::now())
        .map_err(|e| TagError::service(operation, e))?
        .commit()
        .await
        .map_err(|e| TagError::service(operation, e))?;
    let field_changes = crate::generated::TagFieldChanges::compute(Some(&before), Some(&updated));
    let mutation = Mutation::new(
        MutationKind::Update,
        Some(before),
        Some(updated.clone()),
        field_changes,
        v,
    );
    TagHistoryWriter
        .on_mutation_with_tag_id(&mutation, Some(id))
        .await
        .map_err(|e| TagError::service(operation, e))?;
    let owner = owner_display(id, caller_user_id(v).await.as_deref(), v).await;
    Ok(to_detail_dto_with_id(&updated, id, owner))
}

/// Delete a tag by id and write its `deleted` history row.
///
/// Authorizes Delete for the caller (owner, an active service user acting for the
/// owner, or System), appends history under the
/// session actor, then deletes the tag with the same actor so
/// `HistorySource` cascade can clear `tag_history` via delete `defer_to_edge`
/// (parent Delete) — no System elevate.
pub async fn delete(id: &str, v: &Valence) -> Result<(), TagError> {
    let Some(before) = Tag::get(id, v, valence::use_!(r"In **service**, we **load Tag** so the application can decide what to do next in this workflow. The result is used by **service** logic—not necessarily displayed on a page unless that feature’s UI shows it."))
        .await
        .map_err(|e| TagError::service("delete", e))?
    else {
        return Ok(());
    };
    ensure_caller_owns_tag(id, "delete", v).await?;
    let field_changes = crate::generated::TagFieldChanges::compute(Some(&before), None);
    let mutation = valence::Mutation::new(
        valence::MutationKind::Delete,
        Some(before),
        None,
        field_changes,
        v,
    );
    TagHistoryWriter
        .on_mutation_with_tag_id(&mutation, Some(id))
        .await
        .map_err(|e| TagError::service("delete", e))?;
    Tag::delete(id, v, valence::use_!(r"When **service** finishes cleanup, we **remove Tag** so leftover rows do not remain after the operation. Only the cleanup path for **service** uses this step; it is not shown as a standalone end-user page by itself."))
        .await
        .map_err(|e| TagError::service("delete", e))?;
    Ok(())
}

/// Load a single tag by id as a [`TagDetailDto`], resolving its owner display label.
pub async fn get(id: &str, v: &Valence) -> Result<Option<TagDetailDto>, TagError> {
    let Some(tag) = Tag::get(id, v, valence::use_!(r"In **service**, we **load Tag** so the application can decide what to do next in this workflow. The result is used by **service** logic—not necessarily displayed on a page unless that feature’s UI shows it."))
        .await
        .map_err(|e| TagError::service("get", e))?
    else {
        return Ok(None);
    };
    let owner = owner_display(id, caller_user_id(v).await.as_deref(), v).await;
    Ok(Some(to_detail_dto_with_id(&tag, id, owner)))
}

/// Load the tag whose name matches `name` ignoring case and surrounding
/// whitespace. Returns `Ok(None)` when no tag matches or `name` is blank.
pub async fn get_by_name(name: &str, v: &Valence) -> Result<Option<TagDetailDto>, TagError> {
    let name_key = normalize_name_key(name);
    if name_key.is_empty() {
        return Ok(None);
    }
    let Some(tag) = Tag::query(v, valence::use_!(r"In **service**, we **load Tag** by its normalized name so callers can resolve a label someone typed to the catalog row. The result is used by **service** logic—not necessarily displayed on a page unless that feature’s UI shows it."))
        .where_name_key(StringPredicate::Equals(name_key))
        .first()
        .await
        .map_err(|e| TagError::service("get_by_name", e))?
    else {
        return Ok(None);
    };
    let id = record_id_str(&tag);
    let owner = owner_display(&id, caller_user_id(v).await.as_deref(), v).await;
    Ok(Some(to_detail_dto_with_id(&tag, &id, owner)))
}

/// List active tags, newest update first.
///
/// Optionally filters by a name-contains `search` term (ignoring case) and/or
/// exact `taxonomy`. Archived tags are left out; use
/// [`list_including_archived`] for them.
pub async fn list(
    v: &Valence,
    search: Option<String>,
    taxonomy: Option<String>,
) -> Result<Vec<TagRowDto>, TagError> {
    // Valence's query builder has no "not equals" or OR predicate, so
    // "status is not archived, or unset" can't be expressed in the query.
    let rows = list_rows(v, search, taxonomy).await?;
    Ok(rows.into_iter().filter(|r| !r.archived).collect())
}

/// Like [`list`], but archived tags are included (see [`TagRowDto::archived`]).
pub async fn list_including_archived(
    v: &Valence,
    search: Option<String>,
    taxonomy: Option<String>,
) -> Result<Vec<TagRowDto>, TagError> {
    list_rows(v, search, taxonomy).await
}

async fn list_rows(
    v: &Valence,
    search: Option<String>,
    taxonomy: Option<String>,
) -> Result<Vec<TagRowDto>, TagError> {
    let mut q = Tag::query(
        v,
        valence::use_!(
            r"In **service**, we **list Tag** so the product can show or process the matching set for this workflow. Callers allowed for **service** use the list; it is not a public dump of every field to anonymous visitors."
        ),
    );
    let search = search.map(|s| normalize_name_key(&s));
    if let Some(term) = search.filter(|s| !s.is_empty()) {
        q = q.where_name_key(StringPredicate::Contains(term));
    }
    if let Some(tax) = taxonomy.filter(|s| !s.trim().is_empty()) {
        q = q.where_taxonomy(StringPredicate::Equals(tax));
    }
    let rows = q
        .order_by_updated_at(valence::query::SortDirection::Desc)
        .await
        .map_err(|e| TagError::service("list", e))?;
    let caller = caller_user_id(v).await;
    let mut out = Vec::with_capacity(rows.len());
    for tag in rows {
        let id = record_id_str(&tag);
        let owner = owner_display(&id, caller.as_deref(), v).await;
        out.push(to_row_dto(&tag, owner));
    }
    Ok(out)
}
