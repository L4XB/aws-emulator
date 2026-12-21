// SPDX-License-Identifier: CC0-1.0

//! Which identifiers this service's request PATHS can carry.
//!
//! An identifier bound as an `@httpLabel` is part of the request target: it is
//! read while the URI is being resolved to a resource, which happens before any
//! input shape is validated and before any store is read. A label in no form the
//! service assigns for that resource therefore addresses no resource at all, and
//! the answer is the one this service gives a request target it could not parse —
//! [`super::INVALID_URI_CODE`] at [`super::INVALID_URI_STATUS`] with
//! [`super::INVALID_URI_MESSAGE`] and the resource-relative path in the `URI`
//! member beside it — rather than a missing resource or a shape violation stated
//! in the framework's validation vocabulary.
//!
//! The form of each identifier is the form the SERVICE hands it out in:
//!
//! * an S3 Access Grants LOCATION is addressed by the id its registration was
//!   assigned — "S3 Access Grants assigns the ID `default` to the default
//!   location `s3://` and assigns an auto-generated ID to other locations that
//!   you register" (`smithy_query(query="doc",
//!   shape="DeleteAccessGrantsLocationRequest", member="AccessGrantsLocationId")`),
//!   so the two forms are the documented default id
//!   ([`super::ACCESS_GRANTS_LOCATION_DEFAULT_ID`]) and a generated one
//!   ([`service_assigned_id`]);
//! * an access GRANT is addressed by the id its create was assigned — "S3 Access
//!   Grants auto-generates this ID when you create the access grant"
//!   (`GetAccessGrantRequest$AccessGrantId`) — so the generated form alone;
//! * an asynchronous Multi-Region Access Point request is addressed by the token
//!   the submitting call answered with ([`super::async_request_token_arn`]), so a
//!   label longer than the longest token this service could have minted
//!   ([`ADDRESSABLE_ASYNC_REQUEST_TOKEN_LEN`]) is not a token it ever handed out;
//! * a Multi-Region Access Point is addressed BY NAME, and a name is one path
//!   segment and the leading label of the access point's alias host, so a segment
//!   longer than the longest name the model admits
//!   ([`MULTI_REGION_ACCESS_POINT_NAME_MAX_LEN`]) is not something a path can
//!   carry as a name.
//!
//! The rules an identifier is held to ONCE it has been read are not these: an id
//! of an addressable form naming nothing is that resource being missing, and a
//! name within the addressable length that an access point may not be GIVEN is a
//! request this service will not carry out
//! ([`super::INVALID_MULTI_REGION_ACCESS_POINT_NAME_MESSAGE`]). Two identifier
//! spaces of this service already read their own form elsewhere, for the same
//! reason and with the same answer: an access point's name
//! ([`super::addressable_access_point_name`]) and a Storage Lens configuration id
//! ([`super::addressable_storage_lens_config_id`]).

/// The length of a service-assigned identifier: the `8-4-4-4-12` UUID form every
/// id this crate mints is rendered in (`super::uuid_from_digest`).
const SERVICE_ASSIGNED_ID_LEN: usize = 36;

/// How many hex digits sit between the hyphens of that form.
const SERVICE_ASSIGNED_ID_GROUPS: [usize; 5] = [8, 4, 4, 4, 12];

/// Whether `id` is written in the form this service ASSIGNS a resource id in: the
/// `8-4-4-4-12` lowercase-hex UUID every create of this crate hands out
/// (`super::new_resource_uuid`).
///
/// Read off the text alone, so it says whether an id COULD name a resource of
/// this service, never whether one does: a released id keeps its form, and the
/// store is what says the resource is gone.
pub fn service_assigned_id(id: &str) -> bool {
    if id.len() != SERVICE_ASSIGNED_ID_LEN {
        return false;
    }
    let lowercase_hex = |group: &str| {
        group
            .chars()
            .all(|character| character.is_ascii_hexdigit() && !character.is_ascii_uppercase())
    };
    let mut groups = id.split('-');
    SERVICE_ASSIGNED_ID_GROUPS.iter().all(|digits| {
        groups
            .next()
            .is_some_and(|group| group.len() == *digits && lowercase_hex(group))
    }) && groups.next().is_none()
}

/// Whether `location_id` is one a path can carry as an S3 Access Grants location
/// id: the documented id of the default location, or an id of the form S3 Access
/// Grants assigns a registration it generates one for.
pub fn addressable_access_grants_location_id(location_id: &str) -> bool {
    location_id == super::ACCESS_GRANTS_LOCATION_DEFAULT_ID || service_assigned_id(location_id)
}

/// Whether `grant_id` is one a path can carry as an access grant id: the form S3
/// Access Grants auto-generates a grant's id in. A grant has no documented
/// constant id, so this is its only form.
pub fn addressable_access_grant_id(grant_id: &str) -> bool {
    service_assigned_id(grant_id)
}

/// The longest a Multi-Region Access Point NAME can be: the maximum the model
/// states for `MultiRegionAccessPointName` (`@length(min 0, max 50)`, pattern
/// `^[a-z0-9][-a-z0-9]{1,48}[a-z0-9]$`, per `smithy_query(query="shape",
/// shape="MultiRegionAccessPointName")`).
pub const MULTI_REGION_ACCESS_POINT_NAME_MAX_LEN: usize = 50;

/// Whether `name` is one a path can carry as a Multi-Region Access Point name: at
/// most [`MULTI_REGION_ACCESS_POINT_NAME_MAX_LEN`] characters.
///
/// The length alone: a segment longer than the longest name the model admits is
/// not something this service can read as a name at all, while a segment it CAN
/// read names an access point whether or not the name is one an access point may
/// be given — that remaining rule is the name's own, and a name outside it is
/// answered as a request this service will not carry out.
pub fn addressable_multi_region_access_point_name(name: &str) -> bool {
    name.chars().count() <= MULTI_REGION_ACCESS_POINT_NAME_MAX_LEN
}

/// How long the Region segment of a minted token is allowed to be: the signing
/// Region the token was minted for, with room to spare for every Region name AWS
/// publishes.
const REGION_SEGMENT_LEN: usize = 32;

/// The length of an AWS account id, which `AccountId`'s own pattern (`^\d{12}$`)
/// fixes.
const ACCOUNT_ID_LEN: usize = 12;

/// The length of the longest verb a minted token names the work in
/// ([`super::ASYNC_VERB_PUT_POLICY`], beside `create` and `delete`).
const LONGEST_ASYNC_VERB_LEN: usize = super::ASYNC_VERB_PUT_POLICY.len();

/// The longest an asynchronous request token this service MINTS can be.
///
/// Every token is the ARN
/// `arn:aws:s3:<region>:<account-id>:async-request/mrap/<verb>/<name>-<id>`
/// ([`super::async_request_token_arn`]), so its longest instance is that fixed
/// text plus the longest each variable part can be: the Region the request was
/// signed for ([`REGION_SEGMENT_LEN`]), the twelve-digit account id, the longest
/// verb this service mints a token for, the longest Multi-Region Access Point
/// name the model admits and the service-assigned id after it.
pub const ADDRESSABLE_ASYNC_REQUEST_TOKEN_LEN: usize = "arn:aws:s3:".len()
    + REGION_SEGMENT_LEN
    + ":".len()
    + ACCOUNT_ID_LEN
    + ":".len()
    + "async-request/mrap/".len()
    + LONGEST_ASYNC_VERB_LEN
    + "/".len()
    + MULTI_REGION_ACCESS_POINT_NAME_MAX_LEN
    + "-".len()
    + SERVICE_ASSIGNED_ID_LEN;

/// Whether `token` is one a path can carry as an asynchronous request token: at
/// most [`ADDRESSABLE_ASYNC_REQUEST_TOKEN_LEN`] characters.
///
/// A token is OPAQUE to its holder — the service handed it out and the client only
/// ever hands it back — so the form it is held to is the form this service mints,
/// and the only part of that form a path can break is its length: a label longer
/// than any token this service could have minted names no request it ever answered
/// with one. A token within that length is RESOLVED against the requests the store
/// holds, whatever its text, so one that resolves to nothing is the not-found
/// answer rather than an unparseable target.
pub fn addressable_async_request_token(token: &str) -> bool {
    token.chars().count() <= ADDRESSABLE_ASYNC_REQUEST_TOKEN_LEN
}

#[cfg(test)]
mod tests {
    //! The forms themselves. The crate's integration suite drives the refusal of
    //! a path carrying an identifier outside them end to end over HTTP.

    use super::*;

    #[test]
    fn only_the_form_this_service_assigns_is_an_addressable_resource_id() {
        let minted = "7d9f2a1b-4c6e-4f80-9a3d-0b15e7c4d2a9";
        // (case, the id a path carries, whether it is a form the service assigns)
        let cases: [(&str, String, bool); 12] = [
            ("an id in the minted form", minted.to_string(), true),
            (
                "every digit a zero",
                "00000000-0000-0000-0000-000000000000".to_string(),
                true,
            ),
            (
                "every digit an f",
                "ffffffff-ffff-ffff-ffff-ffffffffffff".to_string(),
                true,
            ),
            (
                "an upper-case rendering of the form",
                minted.to_uppercase(),
                false,
            ),
            (
                "the form with its hyphens dropped",
                minted.replace('-', ""),
                false,
            ),
            (
                "the form regrouped",
                "7d9f2a1b4c6e-4f80-9a3d-0b15e7c4-d2a9".to_string(),
                false,
            ),
            (
                "a non-hex character in the form",
                minted.replacen('7', "g", 1),
                false,
            ),
            (
                "one character short of the form",
                minted[..SERVICE_ASSIGNED_ID_LEN - 1].to_string(),
                false,
            ),
            ("one character past the form", format!("{minted}0"), false),
            ("the shortest id the model admits", "a".to_string(), false),
            ("the longest id the model admits", "z".repeat(64), false),
            (
                "a hyphenated id of no minted form",
                "no-such-resource-0001".to_string(),
                false,
            ),
        ];
        for (case, id, assigned) in cases {
            let read = service_assigned_id(&id);
            assert_eq!(
                read, assigned,
                "case {case:?}: expected service_assigned_id({id:?})={assigned}, got {read}"
            );
            // A grant id has exactly the assigned form; a location id has that
            // form or the documented default.
            let as_grant = addressable_access_grant_id(&id);
            assert_eq!(
                as_grant, assigned,
                "case {case:?}: expected the grant id {id:?} to be addressable={assigned}, got \
                 {as_grant}"
            );
            let as_location = addressable_access_grants_location_id(&id);
            assert_eq!(
                as_location, assigned,
                "case {case:?}: expected the location id {id:?} to be addressable={assigned}, got \
                 {as_location}"
            );
        }
        // The one id the documentation NAMES rather than assigns is addressable
        // as a location id, and names no grant at all.
        assert!(
            addressable_access_grants_location_id(super::super::ACCESS_GRANTS_LOCATION_DEFAULT_ID),
            "the documented default location id must be addressable as a location id"
        );
        assert!(
            !addressable_access_grant_id(super::super::ACCESS_GRANTS_LOCATION_DEFAULT_ID),
            "the default location id names no grant, so it is no grant id"
        );
    }

    #[test]
    fn a_name_longer_than_the_model_admits_is_no_name_a_path_can_carry() {
        let longest = "m".repeat(MULTI_REGION_ACCESS_POINT_NAME_MAX_LEN);
        // (case, the name segment, whether a path can carry it)
        let cases: [(&str, String, bool); 5] = [
            ("the shortest name the pattern admits", "abc".to_string(), true),
            ("the longest name the model admits", longest.clone(), true),
            ("one character past the longest", format!("{longest}x"), false),
            ("far past the longest", "m".repeat(200), false),
            // Within the length, so the path carries it: whether an access point
            // may be GIVEN the name is the name's own rule, answered later.
            ("a name the pattern does not admit", "Mrap".to_string(), true),
        ];
        for (case, name, addressable) in cases {
            let read = addressable_multi_region_access_point_name(&name);
            assert_eq!(
                read, addressable,
                "case {case:?}: expected the name of {} characters to be \
                 addressable={addressable}, got {read}",
                name.chars().count()
            );
        }
    }

    #[test]
    fn a_token_longer_than_any_this_service_mints_is_no_token_a_path_can_carry() {
        let minted = super::super::async_request_token_arn(
            "ap-southeast-4",
            super::super::ASYNC_VERB_PUT_POLICY,
            "123456789012",
            &"m".repeat(MULTI_REGION_ACCESS_POINT_NAME_MAX_LEN),
            "client-token",
            "details",
        );
        // (case, the token the path carries, whether the path can carry it)
        let cases: [(&str, String, bool); 6] = [
            ("a token this service minted", minted.clone(), true),
            (
                "a token in the minted form naming another request",
                format!(
                    "arn:aws:s3:us-west-2:000000000000:async-request/mrap/create/{}",
                    "0".repeat(SERVICE_ASSIGNED_ID_LEN)
                ),
                true,
            ),
            ("a token that is no ARN at all", "not-an-arn".to_string(), true),
            (
                "a token at the length a minted one can reach",
                "a".repeat(ADDRESSABLE_ASYNC_REQUEST_TOKEN_LEN),
                true,
            ),
            (
                "a token one character past it",
                "a".repeat(ADDRESSABLE_ASYNC_REQUEST_TOKEN_LEN + 1),
                false,
            ),
            (
                "a token at the modelled maximum length",
                format!("arn:{}", "a".repeat(1020)),
                false,
            ),
        ];
        for (case, token, addressable) in cases {
            let read = addressable_async_request_token(&token);
            assert_eq!(
                read, addressable,
                "case {case:?}: expected the token of {} characters to be \
                 addressable={addressable}, got {read}",
                token.chars().count()
            );
        }
        // The bound really is the longest token this service mints: one just
        // minted for the longest verb, the longest name and a Region name fits
        // inside it.
        assert!(
            minted.chars().count() <= ADDRESSABLE_ASYNC_REQUEST_TOKEN_LEN,
            "a minted token of {} characters must fit the addressable bound of \
             {ADDRESSABLE_ASYNC_REQUEST_TOKEN_LEN}",
            minted.chars().count()
        );
    }
}
