//! Reusable privacy policy rules for tag Valence schemas.

use async_trait::async_trait;
use lepton_identity::service_users::active_service_user_owner;
use std::any::Any;
use valence::ownership::{OwnerResolver, OwnershipService};
use valence::{
    Actor, ActorContext, Error, OwnerKind, OwnerRef, PolicyEvaluator, PrivacyOperation, Valence,
};

/// Whether the `valence_data_ownership` row for the tag `record` names `user_id` as owner.
///
/// Rows with no id or no ownership row never match.
///
/// # Errors
///
/// Returns the ownership lookup's error when the backend read fails.
pub async fn owner_matches(
    record: &serde_json::Value,
    user_id: &str,
    v: &Valence,
) -> valence::Result<bool> {
    // SQLite/mem rows may store `id` as a string or as `{ table, id }`.
    let Some(record_id) = record
        .get("id")
        .and_then(|v| valence::extract_id_from_select_value(v).ok())
    else {
        return Ok(false);
    };
    let bare = valence::ownership::normalize_record_id_for_ownership(&record_id);
    let ownership = OwnershipService::get_ownership_json("tag", &bare, v).await?;
    Ok(ownership.is_some_and(|row| ownership_names(&row, user_id)))
}

/// Whether a `valence_data_ownership` row's `owner_id` is `user_id`, ignoring the
/// `user:` prefix either side may carry.
pub(crate) fn ownership_names(ownership: &serde_json::Value, user_id: &str) -> bool {
    let actor_owner = valence::ownership::normalize_record_id_for_ownership(user_id);
    ownership
        .get("owner_id")
        .and_then(|v| v.as_str())
        .map(valence::ownership::normalize_record_id_for_ownership)
        == Some(actor_owner)
}

/// The user the actor writes for: a signed-in user's own id, or the owner of an
/// active service user. `None` for anyone else, including suspended, deleted or
/// unknown service users.
pub(crate) async fn acting_user_id(actor: &Actor, v: &Valence) -> Option<String> {
    match actor {
        Actor::User { user_id } => Some(user_id.clone()),
        Actor::ServiceUser { service_name } => active_service_user_owner(service_name, v)
            .await
            .and_then(|owner| owner.user_id().map(str::to_string)),
        Actor::System { .. } | Actor::Anonymous => None,
    }
}

fn parse_actor(actor: &dyn ActorContext) -> valence::Result<Actor> {
    serde_json::from_value(actor.actor_json().clone())
        .map_err(|e| Error::Internal(format!("invalid actor context: {e}")))
}

/// Privacy policy allowing access when the `valence_data_ownership` owner
/// matches the requesting actor's user id.
#[derive(Debug, Clone, Copy)]
pub struct TagDataOwner;

#[async_trait]
impl PolicyEvaluator for TagDataOwner {
    fn name(&self) -> &'static str {
        "tag::TAG_DATA_OWNER"
    }

    fn description(&self) -> Option<&'static str> {
        Some("Allow when valence_data_ownership owner matches the actor user")
    }

    async fn evaluate(
        &self,
        _op: PrivacyOperation,
        record: &serde_json::Value,
        actor: &dyn ActorContext,
        v: &Valence,
    ) -> valence::Result<bool> {
        let actor = parse_actor(actor)?;
        let Some(user_id) = actor.user_id() else {
            return Ok(false);
        };
        owner_matches(record, user_id, v).await
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// Shared [`TagDataOwner`] instance for use in schema `privacy_policies` declarations.
pub const TAG_DATA_OWNER: TagDataOwner = TagDataOwner;

/// Privacy policy allowing a signed-in user, and refusing every service user.
///
/// It stands in for Valence's `AUTHENTICATED`, which also admits every service user, so
/// tag lists this rule for people and gives service users their own rules
/// ([`TagReadActiveServiceUser`], [`TagCreateActiveServiceUser`]).
#[derive(Debug, Clone, Copy)]
pub struct TagSignedInUser;

#[async_trait]
impl PolicyEvaluator for TagSignedInUser {
    fn name(&self) -> &'static str {
        "tag::TAG_SIGNED_IN_USER"
    }

    fn description(&self) -> Option<&'static str> {
        Some("Allow a signed-in user; service users are refused")
    }

    async fn evaluate(
        &self,
        _op: PrivacyOperation,
        _record: &serde_json::Value,
        actor: &dyn ActorContext,
        _v: &Valence,
    ) -> valence::Result<bool> {
        let actor = parse_actor(actor)?;
        Ok(actor.is_user())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// Shared [`TagSignedInUser`] instance for use in schema `privacy_policies` declarations.
pub const TAG_SIGNED_IN_USER: TagSignedInUser = TagSignedInUser;

/// Privacy policy allowing a read when the actor is an active service user that acts
/// for a user, so the service user sees the shared catalog the way its owner does.
///
/// The actor must be an `Actor::ServiceUser` that Lepton's
/// [`active_service_user_owner`] resolves to an owning user: a canonical `svc:<id>`
/// name whose stored row is `active`, not pending deletion, and has a `user` owner.
/// Any other service user (ingest or infra workers) is denied. It covers read only;
/// [`TagCreateActiveServiceUser`] and [`TagActiveServiceUserForOwner`] cover writes.
///
/// Lepton's `SERVICE_USER_ACTIVE` rule matches rows through a `user` field, which tag
/// rows do not have (ownership lives in `valence_data_ownership`), so this rule
/// calls the resolver directly. The resolver reads the row from the backend, so the
/// check does not elevate the caller.
#[derive(Debug, Clone, Copy)]
pub struct TagReadActiveServiceUser;

#[async_trait]
impl PolicyEvaluator for TagReadActiveServiceUser {
    fn name(&self) -> &'static str {
        "tag::TAG_READ_ACTIVE_SERVICE_USER"
    }

    fn description(&self) -> Option<&'static str> {
        Some("Allow read when the actor is an active service user owned by a user")
    }

    async fn evaluate(
        &self,
        op: PrivacyOperation,
        _record: &serde_json::Value,
        actor: &dyn ActorContext,
        v: &Valence,
    ) -> valence::Result<bool> {
        if !matches!(op, PrivacyOperation::Read) {
            return Ok(false);
        }
        let actor = parse_actor(actor)?;
        let Actor::ServiceUser { service_name } = &actor else {
            return Ok(false);
        };
        Ok(active_service_user_owner(service_name, v).await.is_some())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// Shared [`TagReadActiveServiceUser`] instance for use in schema `privacy_policies` declarations.
pub const TAG_READ_ACTIVE_SERVICE_USER: TagReadActiveServiceUser = TagReadActiveServiceUser;

/// Privacy policy allowing an active service user to create a tag for its owner.
///
/// The actor must be an `Actor::ServiceUser` that [`active_service_user_owner`]
/// resolves to an owning user, the same test as [`TagReadActiveServiceUser`]. The new
/// tag is recorded as the owner's, not the service user's: [`TagOwnerResolver`] writes
/// the ownership row. Suspended, deleted, ownerless and built-in service users are
/// denied.
#[derive(Debug, Clone, Copy)]
pub struct TagCreateActiveServiceUser;

#[async_trait]
impl PolicyEvaluator for TagCreateActiveServiceUser {
    fn name(&self) -> &'static str {
        "tag::TAG_CREATE_ACTIVE_SERVICE_USER"
    }

    fn description(&self) -> Option<&'static str> {
        Some("Allow create when the actor is an active service user owned by a user")
    }

    async fn evaluate(
        &self,
        op: PrivacyOperation,
        _record: &serde_json::Value,
        actor: &dyn ActorContext,
        v: &Valence,
    ) -> valence::Result<bool> {
        if !matches!(op, PrivacyOperation::Create) {
            return Ok(false);
        }
        let Actor::ServiceUser { service_name } = parse_actor(actor)? else {
            return Ok(false);
        };
        Ok(active_service_user_owner(&service_name, v).await.is_some())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// Shared [`TagCreateActiveServiceUser`] instance for use in schema `privacy_policies` declarations.
pub const TAG_CREATE_ACTIVE_SERVICE_USER: TagCreateActiveServiceUser = TagCreateActiveServiceUser;

/// Privacy policy allowing an active service user to update or delete a tag its
/// owner owns.
///
/// [`active_service_user_owner`] resolves the service user to its owning user, and
/// [`owner_matches`] compares that user with the tag's `valence_data_ownership` row,
/// the same comparison [`TagDataOwner`] makes for a person. A service user whose
/// owner does not own the tag is denied, and so is any service user the resolver
/// rejects.
#[derive(Debug, Clone, Copy)]
pub struct TagActiveServiceUserForOwner;

#[async_trait]
impl PolicyEvaluator for TagActiveServiceUserForOwner {
    fn name(&self) -> &'static str {
        "tag::TAG_ACTIVE_SERVICE_USER_FOR_OWNER"
    }

    fn description(&self) -> Option<&'static str> {
        Some("Allow update or delete when an active service user's owner owns the tag")
    }

    async fn evaluate(
        &self,
        op: PrivacyOperation,
        record: &serde_json::Value,
        actor: &dyn ActorContext,
        v: &Valence,
    ) -> valence::Result<bool> {
        if !matches!(op, PrivacyOperation::Update | PrivacyOperation::Delete) {
            return Ok(false);
        }
        let actor = parse_actor(actor)?;
        if !matches!(actor, Actor::ServiceUser { .. }) {
            return Ok(false);
        }
        let Some(owner_id) = acting_user_id(&actor, v).await else {
            return Ok(false);
        };
        owner_matches(record, &owner_id, v).await
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// Shared [`TagActiveServiceUserForOwner`] instance for use in schema `privacy_policies` declarations.
pub const TAG_ACTIVE_SERVICE_USER_FOR_OWNER: TagActiveServiceUserForOwner =
    TagActiveServiceUserForOwner;

/// Picks the owner recorded for a new tag.
///
/// A tag created by an active service user belongs to the service user's owner, so
/// the owner can later edit it and the owner rules match it. Every other actor owns
/// what it creates, as with Valence's default. A service user the resolver rejects
/// at write time (suspended between the privacy check and the write) gets
/// [`Error::Privacy`] and no ownership row.
#[derive(Debug, Clone, Copy, Default)]
pub struct TagOwnerResolver;

#[async_trait]
impl OwnerResolver for TagOwnerResolver {
    async fn resolve_owner(
        &self,
        _record: &serde_json::Value,
        actor: &Actor,
        v: &Valence,
    ) -> valence::Result<OwnerRef> {
        if !matches!(actor, Actor::ServiceUser { .. }) {
            return Ok(OwnerRef::from_actor(actor));
        }
        let owner_id = acting_user_id(actor, v).await.ok_or_else(|| {
            Error::Privacy("tag: service user has no active owner to own the tag".into())
        })?;
        Ok(OwnerRef {
            owner_id,
            owner_kind: OwnerKind::User,
        })
    }
}
