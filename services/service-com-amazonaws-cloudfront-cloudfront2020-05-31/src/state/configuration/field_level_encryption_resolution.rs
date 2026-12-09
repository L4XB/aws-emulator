// SPDX-License-Identifier: CC0-1.0

//! Resolving a SUBMITTED field-level encryption configuration — and the profile configuration
//! beside it — into the record this service stores: every member CloudFront materialises for a
//! request that leaves it out, and nothing else.
//!
//! The same rule [`resolve_distribution_config`] states, over the field-level encryption
//! resources: the resolution happens ONCE, where the configuration is stored, so the create,
//! every later read and every read-modify-write round trip answer from the one resolved record.
//! A SUBMODULE of [`super`] so that one concern lives in one file; `pub use` keeps every name
//! reachable as `crate::state::<name>`.

use super::*;

/// Resolve every member of a submitted `FieldLevelEncryptionConfig` that the SERVICE
/// supplies.
///
/// [`resolve_distribution_config`]'s rule, over a field-level encryption configuration:
///
/// * `Comment` is "An optional comment about the configuration" — free text the
///   configuration carries, which for one that states none is the empty text rather than no
///   member at all, so a round trip through `UpdateFieldLevelEncryptionConfig` does not turn
///   the member's presence into its absence;
/// * `QueryArgProfileConfig` is the mapping every stored configuration carries — an update
///   of one cannot leave it out ([`QUERY_ARG_PROFILE_CONFIG_REQUIRED_MESSAGE`]) — so a
///   configuration created without one carries the mapping that maps nothing
///   ([`default_query_arg_profile_config`]);
/// * `QueryArgProfileConfig$QueryArgProfiles$Items` is the list that wrapper's `Quantity`
///   counts, carried by every mapping this service stores — empty where the wrapper maps
///   nothing ([`resolve_query_arg_profiles`]), so a read reports the empty list beside the
///   quantity rather than leaving the member out;
///   `QueryArgProfileConfig$ForwardWhenQueryArgProfileIsUnknown` is the configuration's ONE
///   posture for a request it cannot resolve a profile for, so it is supplied from the
///   content type section's own flag ([`unresolvable_request_is_forwarded`]) rather than
///   taken from the query argument section the request submitted;
/// * `ContentTypeProfileConfig` is the content type-profile mapping every stored
///   configuration carries, so a configuration created without one carries the mapping
///   CloudFront supplies for it ([`default_content_type_profile_config`]).
///
/// Nothing else is supplied: a section the request DID state is stored as stated, down to
/// whether it states its wrapper at all, with that wrapper's `Items` list filled in
/// ([`resolve_query_arg_profiles`]) and its forwarding flag read as above.
pub fn resolve_field_level_encryption_config(
    mut config: FieldLevelEncryptionConfig,
) -> FieldLevelEncryptionConfig {
    config.comment = Some(config.comment.unwrap_or_default());
    // The posture is read from the content type section as the REQUEST states it — before
    // that section is itself resolved — so a configuration that states none takes the
    // posture of the section this service supplies for it.
    let forwards_unresolvable = unresolvable_request_is_forwarded(&config);
    let mut query_arg_profile_config = config
        .query_arg_profile_config
        .map(resolve_query_arg_profile_config)
        .unwrap_or_else(default_query_arg_profile_config);
    query_arg_profile_config.forward_when_query_arg_profile_is_unknown = forwards_unresolvable;
    config.query_arg_profile_config = Some(query_arg_profile_config);
    config.content_type_profile_config = Some(
        config
            .content_type_profile_config
            .unwrap_or_else(default_content_type_profile_config),
    );
    config
}

/// Whether a submitted field-level encryption configuration FORWARDS a request CloudFront
/// cannot resolve a profile for.
///
/// A configuration carries one such posture, not two: a request whose fields CloudFront has no
/// profile to encrypt is either forwarded to the origin with them in the clear or answered
/// with an error, and the member that states it is
/// `ContentTypeProfileConfig$ForwardWhenContentTypeIsUnknown` — "If true, content is forwarded
/// without being encrypted when the content type is unknown. If false (the default), an error
/// is returned when the content type is unknown."
/// ([`resolve_query_arg_profile_config`] states what that makes of the query argument
/// section's own flag, which words the same decision for a request whose named profile cannot
/// be resolved). A configuration that states no content type section states no posture, and
/// the section this service supplies for it takes the setting the model calls the default
/// ([`default_content_type_profile_config`]), so such a configuration does not forward.
pub(super) fn unresolvable_request_is_forwarded(config: &FieldLevelEncryptionConfig) -> bool {
    config
        .content_type_profile_config
        .as_ref()
        .is_some_and(|content_type| content_type.forward_when_content_type_is_unknown)
}

/// The content type-profile mapping a field-level encryption configuration that states none
/// carries.
///
/// Field-level encryption reads the fields it encrypts out of a request BODY, and the one
/// body layout it can read them from is the one the model's `Format` enum admits a single
/// value for — `URLEncoded`, the layout of an `application/x-www-form-urlencoded` body
/// (`smithy_query(query="shape",shape="Format,ContentTypeProfile")`). So the mapping
/// CloudFront supplies covers that one content type under that one format, names no profile
/// of its own — `ContentTypeProfile$ProfileId` is "the profile ID for a field-level
/// encryption content type-profile mapping", and a supplied mapping designates none, leaving
/// the profile to the query argument-profile mapping beside it — and does not forward a body
/// whose content type it does not cover.
pub fn default_content_type_profile_config() -> ContentTypeProfileConfig {
    ContentTypeProfileConfig {
        forward_when_content_type_is_unknown: false,
        content_type_profiles: Some(ContentTypeProfiles {
            quantity: 1,
            items: Some(vec![ContentTypeProfile {
                format: URL_ENCODED_FORMAT.to_string(),
                profile_id: Some(String::new()),
                content_type: FORM_URLENCODED_CONTENT_TYPE.to_string(),
            }]),
        }),
    }
}

/// The only value the model's `Format` enum admits for a content type-profile mapping
/// (`smithy_query(query="shape",shape="Format")` lists it and nothing else).
pub const URL_ENCODED_FORMAT: &str = "URLEncoded";

/// The content type whose body layout `URL_ENCODED_FORMAT` names, and the one the mapping
/// CloudFront supplies covers.
pub const FORM_URLENCODED_CONTENT_TYPE: &str = "application/x-www-form-urlencoded";

/// Resolve the one member of a submitted `QueryArgProfileConfig` the SERVICE supplies from the
/// section itself: the `Items` list of the wrapper the section states
/// ([`resolve_query_arg_profiles`]).
///
/// `ForwardWhenQueryArgProfileIsUnknown` is not one of them, and is not the caller's either.
/// The member is a `@required` boolean the model gives no `@default` — "Flag to set if you want
/// a request to be forwarded to the origin even if the profile specified by the field-level
/// encryption query argument, fle-profile, is unknown" — and it states the configuration's
/// posture towards a request CloudFront cannot resolve a profile for, which a configuration
/// carries ONCE ([`unresolvable_request_is_forwarded`]): the document this resolution produces
/// carries that posture, that document IS the record the write stores, and every projection of
/// the record reports the same boolean back.
pub(super) fn resolve_query_arg_profile_config(
    mut config: QueryArgProfileConfig,
) -> QueryArgProfileConfig {
    config.query_arg_profiles = config.query_arg_profiles.map(resolve_query_arg_profiles);
    config
}

/// Resolve the `Items` list of a `QueryArgProfiles` wrapper a request states: the mapping
/// CloudFront stores carries its list, so a wrapper that carries no entries carries the EMPTY
/// list rather than no list member at all.
///
/// The wrapper is "a `Quantity` beside the `Items` the quantity counts", and the stored
/// mapping that maps nothing is the one this service supplies for a configuration stating no
/// mapping at all ([`empty_query_arg_profiles`]) — `Quantity` 0 beside an empty list, which is
/// the mapping CloudFront's own answers report for such a configuration. A request that states
/// the wrapper without its optional `Items` describes that same mapping, so it is stored as
/// that mapping and every later read reports the empty list beside the quantity rather than
/// turning a list the request stated as empty into a member that is absent.
pub(super) fn resolve_query_arg_profiles(mut profiles: QueryArgProfiles) -> QueryArgProfiles {
    profiles.items = Some(profiles.items.unwrap_or_default());
    profiles
}

/// The `QueryArgProfiles` wrapper of a mapping that maps no query argument to a profile:
/// `Quantity` 0 beside no entries.
pub(super) fn empty_query_arg_profiles() -> QueryArgProfiles {
    QueryArgProfiles {
        quantity: 0,
        items: Some(Vec::new()),
    }
}

/// The query argument-profile mapping a field-level encryption configuration that states
/// none carries: a mapping of no query argument to any profile, under the configuration's own
/// posture towards a request it cannot resolve a profile for.
///
/// A mapping the SERVICE supplies maps NOTHING, so every profile a viewer could name in the
/// `fle-profile` query argument is unknown to it, and what happens to such a request is the
/// configuration's one posture rather than a second decision this mapping carries: the flag
/// here is the posture ([`unresolvable_request_is_forwarded`]) that
/// [`resolve_field_level_encryption_config`] writes over it, whether or not the request stated
/// this section at all.
///
/// `QueryArgProfileConfig$ForwardWhenQueryArgProfileIsUnknown` is REQUIRED by the model and
/// carries no `@default`, so the mapping cannot be half-present: a configuration that leaves
/// the whole block out still carries the flag, and an update of one cannot leave the block
/// out either ([`QUERY_ARG_PROFILE_CONFIG_REQUIRED_MESSAGE`]), so every reader reports this
/// mapping and a read-modify-write round trip of the configuration stores it again unchanged.
pub fn default_query_arg_profile_config() -> QueryArgProfileConfig {
    QueryArgProfileConfig {
        forward_when_query_arg_profile_is_unknown: false,
        query_arg_profiles: Some(empty_query_arg_profiles()),
    }
}

/// Resolve every member of a submitted `FieldLevelEncryptionProfileConfig` that the SERVICE
/// supplies.
///
/// `Comment` is "An optional comment for the field-level encryption profile" — free text the
/// profile carries, which for one that states none is the empty text rather than no member
/// at all, so a round trip through `UpdateFieldLevelEncryptionProfile` does not turn the
/// member's presence into its absence. `Name`, `CallerReference` and `EncryptionEntities`
/// are required, so nothing is supplied for them.
pub fn resolve_field_level_encryption_profile_config(
    mut config: FieldLevelEncryptionProfileConfig,
) -> FieldLevelEncryptionProfileConfig {
    config.comment = Some(config.comment.unwrap_or_default());
    config
}
