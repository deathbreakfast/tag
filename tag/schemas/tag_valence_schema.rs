#[allow(unused_imports)]
use crate::privacy_policies::{
    TAG_ACTIVE_SERVICE_USER_FOR_OWNER, TAG_CREATE_ACTIVE_SERVICE_USER, TAG_DATA_OWNER,
    TAG_READ_ACTIVE_SERVICE_USER, TAG_SIGNED_IN_USER,
};
use valence::prelude::*;
use valence::privacy_policies::common::SYSTEM_ONLY;

valence_schema! {
    Tag {
        repository: "https://github.com/unified-field-dev/tag",
        table: "tag",
        version: "0.3.0",
        database: crate::embedded_surreal::DEFAULT_STORAGE,
        description: "Shared tag catalog row (name, taxonomy, description). Any signed-in user, or an active service user acting for its owner, may read and create; only the owner, or an active service user acting for the owner, may update, archive or delete. A tag a service user creates belongs to its owner. Archived tags stay readable but are hidden from list and search by default.",

        traits: [HistorySource],

        // A tag created by an active service user is recorded as its owner's.
        ownership: { resolve: crate::privacy_policies::TagOwnerResolver },

        policies: {
            // Shared catalog: any signed-in user may read and create, and so may an
            // active service user acting for its owner. Update and delete need the
            // owner, or an active service user whose owner owns the tag. Other
            // service users are denied.
            read: {
                allow: [TAG_SIGNED_IN_USER, TAG_READ_ACTIVE_SERVICE_USER, SYSTEM_ONLY],
            },
            create: {
                allow: [TAG_SIGNED_IN_USER, TAG_CREATE_ACTIVE_SERVICE_USER, SYSTEM_ONLY],
            },
            update: {
                allow: [TAG_DATA_OWNER, TAG_ACTIVE_SERVICE_USER_FOR_OWNER, SYSTEM_ONLY],
            },
            delete: {
                allow: [TAG_DATA_OWNER, TAG_ACTIVE_SERVICE_USER_FOR_OWNER, SYSTEM_ONLY],
            },
        },

        fields: [
            id: {
                r#type: FieldType::String,
                primary_key: true,
                required: true,
            },
            name: {
                r#type: FieldType::String,
                required: true,
            },
            // `normalize_name_key(name)`; the unique index makes names unique
            // ignoring case and surrounding whitespace.
            name_key: {
                r#type: FieldType::String,
                required: true,
                unique: true,
            },
            taxonomy: {
                r#type: FieldType::String,
                required: false,
            },
            description: {
                r#type: FieldType::String,
                required: false,
            },
            // `active` or `archived`; a missing value reads as `active`.
            status: {
                r#type: FieldType::String,
                required: false,
            },
            created_at: {
                r#type: FieldType::DateTime,
                required: true,
            },
            updated_at: {
                r#type: FieldType::DateTime,
                required: true,
            },
        ],

    }
}
