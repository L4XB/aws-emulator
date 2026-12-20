// SPDX-License-Identifier: CC0-1.0

//! The unit tests of [`super`]: what this service's state module decides on its own,
//! asserted against the functions that decide it rather than over the wire.
//!
//! Split out of [`super`] so the module root holds the state and the rules and this file
//! holds their tests; the end-to-end assertions live in the crate's `tests/` suites.

use super::*;

/// Every not-found sentence names the KIND of resource and never a resource name,
/// and carries the discriminator for that kind.
#[test]
fn a_not_found_names_the_resource_kind_and_no_identifier() {
    for (kind, expected_type, noun) in [
        (ResourceKind::ChannelGroup, "CHANNEL_GROUP", "channel group"),
        (ResourceKind::Channel, "CHANNEL", "channel"),
        (
            ResourceKind::OriginEndpoint,
            "ORIGIN_ENDPOINT",
            "origin endpoint",
        ),
    ] {
        let error = kind.not_found();
        let message = error.message.clone().unwrap_or_default();
        assert!(
            message.contains(noun),
            "case {kind:?}: expected a message naming {noun:?}, got {message:?}"
        );
        assert_eq!(
            error.resource_type_not_found.as_deref(),
            Some(expected_type),
            "case {kind:?}: wrong ResourceTypeNotFound, got {:?}",
            error.resource_type_not_found
        );
    }
    // "an origin endpoint", not "a origin endpoint".
    let endpoint = ResourceKind::OriginEndpoint
        .not_found()
        .message
        .unwrap_or_default();
    assert!(
        endpoint.contains("add an origin endpoint"),
        "case OriginEndpoint: expected the `an` article, got {endpoint:?}"
    );
}

/// Each constraint class maps to its own `ValidationExceptionType`, and the message
/// names the member path that failed without echoing the value that failed it.
#[test]
fn a_violation_sets_both_modeled_members() {
    let cases = [
        (
            ViolationKind::Pattern("^[a-zA-Z0-9_-]+$".to_string()),
            "MEMBER_DOES_NOT_MATCH_PATTERN",
        ),
        (ViolationKind::MissingRequiredMember, "MEMBER_MISSING"),
        (ViolationKind::MinLength(1), "MEMBER_MIN_LENGTH"),
        (ViolationKind::MaxLength(256), "MEMBER_MAX_LENGTH"),
        (
            ViolationKind::MinValue("1".to_string()),
            "MEMBER_MIN_VALUE",
        ),
        (
            ViolationKind::MaxValue("100".to_string()),
            "MEMBER_MAX_VALUE",
        ),
        (
            ViolationKind::EnumValue(vec!["CMAF".to_string()]),
            "MEMBER_INVALID_ENUM_VALUE",
        ),
        (ViolationKind::UniqueItems, "MEMBER_INVALID"),
    ];
    for (kind, expected_type) in cases {
        let violation = Violation {
            path: "channelGroupName".to_string(),
            kind: kind.clone(),
            value: Some("bad name!".to_string()),
            sensitive: false,
        };
        let error = member_validation_failed(&violation);
        assert_eq!(
            error.validation_exception_type.as_deref(),
            Some(expected_type),
            "case {kind:?}: wrong ValidationExceptionType, got {:?}",
            error.validation_exception_type
        );
        let message = error.message.clone().unwrap_or_default();
        assert!(
            message.starts_with("Validation error encountered at request.channelGroupName: "),
            "case {kind:?}: expected the member path in the message, got {message:?}"
        );
        assert!(
            !message.contains("bad name!"),
            "case {kind:?}: the rejected value must not be echoed, got {message:?}"
        );
    }
}

/// A declared constraint is reported by the CLASS it violated whichever member carried
/// it: the page-size member of a paged list, whose only declared constraint is the
/// paginated `@range`, is refused with the same `MEMBER_MIN_VALUE`/`MEMBER_MAX_VALUE` as
/// any other member whose declared range the request fell outside — the member path in
/// the message, not the discriminator, is what says which member it was.
#[test]
fn a_bound_violation_carries_the_constraint_class_at_every_member() {
    // Each bound of a declared range, at the page-size member and at a body member that
    // declares a range of its own, so the discriminator is shown to follow the class and
    // not the member.
    for (path, kind, expected_type) in [
        (
            "maxResults",
            ViolationKind::MinValue("1".to_string()),
            "MEMBER_MIN_VALUE",
        ),
        (
            "maxResults",
            ViolationKind::MaxValue("100".to_string()),
            "MEMBER_MAX_VALUE",
        ),
        (
            "segment.segmentDurationSeconds",
            ViolationKind::MinValue("1".to_string()),
            "MEMBER_MIN_VALUE",
        ),
        (
            "segment.segmentDurationSeconds",
            ViolationKind::MaxValue("30".to_string()),
            "MEMBER_MAX_VALUE",
        ),
    ] {
        let violation = Violation {
            path: path.to_string(),
            kind: kind.clone(),
            value: Some("101".to_string()),
            sensitive: false,
        };
        let error = member_validation_failed(&violation);
        assert_eq!(
            error.validation_exception_type.as_deref(),
            Some(expected_type),
            "case {path} {kind:?}: wrong ValidationExceptionType, got {:?}",
            error.validation_exception_type
        );
        let message = error.message.clone().unwrap_or_default();
        assert!(
            message.starts_with(&format!("Validation error encountered at request.{path}: ")),
            "case {path} {kind:?}: expected the member path in the message, got {message:?}"
        );
    }
}

/// The character-set rendering a `@pattern` refusal states, over the pattern forms
/// this service's model uses plus the ones it must decline to describe.
#[test]
fn a_character_class_pattern_is_stated_as_its_supported_characters() {
    let cases = [
        // `ResourceName`, the shape every resource-name member targets.
        (
            "^[a-zA-Z0-9_-]+$",
            Some("A-Z, a-z, 0-9, _ (underscore), and - (hyphen)"),
        ),
        // A two-item class, which joins with `and` and no comma.
        ("^[a-z0-9]+$", Some("a-z and 0-9")),
        // A one-item class.
        ("^[A-Z]+$", Some("A-Z")),
        // A leading `-` is the literal hyphen, and the ranges are listed first.
        ("^[-a-z]+$", Some("a-z and - (hyphen)")),
        // A range that is not one run of letters or digits (regex reads `_-x` as the
        // code points between them) has no listing, so the whole pattern declines.
        ("^[a-z_-x]+$", None),
        // A descending range is not a range a message can state either.
        ("^[z-a]+$", None),
        // `EntityTag` / `IdempotencyToken`: an escape names no listable set.
        (r"^[\S]+$", None),
        // A negated class states what is forbidden, not what is supported.
        ("^[^a-z]+$", None),
        // Not a single character class at all.
        ("^arn:aws:mediapackagev2:", None),
    ];
    for (pattern, expected) in cases {
        let rendered = pattern_character_set(pattern);
        assert_eq!(
            rendered.as_deref(),
            expected,
            "case {pattern:?}: expected {expected:?}, got {rendered:?}"
        );
    }
}

/// A `@pattern` violation is stated as the characters the member may hold, and every
/// other constraint class as the bound it broke — each followed by the sentence
/// telling the caller to check the value it sent.
#[test]
fn a_constraint_detail_states_the_bound_that_was_broken() {
    let cases = [
        (
            ViolationKind::Pattern("^[a-zA-Z0-9_-]+$".to_string()),
            "Member must contain only supported characters. Supported characters are \
                 A-Z, a-z, 0-9, _ (underscore), and - (hyphen). Check the value you \
                 specified in your request and then try again",
        ),
        (
            ViolationKind::Pattern(r"^[\S]+$".to_string()),
            "Member must not contain any whitespace. Check the \
                 value you specified in your request and then try again",
        ),
        // The same set of admitted values written as a negated whitespace class is the
        // same requirement, so it is stated the same way.
        (
            ViolationKind::Pattern(r"^[^\s]+$".to_string()),
            "Member must not contain any whitespace. Check the \
                 value you specified in your request and then try again",
        ),
        // A class that is neither listable nor the complement of whitespace still falls
        // back to the pattern itself.
        (
            ViolationKind::Pattern(r"^[\w]+$".to_string()),
            "Member must satisfy regular expression pattern: ^[\\w]+$. Check the \
                 value you specified in your request and then try again",
        ),
        (
            ViolationKind::MaxLength(256),
            "Member must have length less than or equal to 256. Check the value you \
                 specified in your request and then try again",
        ),
        (
            ViolationKind::MissingRequiredMember,
            "Member must not be null. Check the value you specified in your request \
                 and then try again",
        ),
    ];
    for (kind, expected) in cases {
        let detail = constraint_detail(&kind);
        assert_eq!(
            detail, expected,
            "case {kind:?}: expected {expected:?}, got {detail:?}"
        );
    }
}

/// Every collection a paged list of this service walks, as a token is bound to it.
fn page_scopes() -> Vec<PageScope<'static>> {
    vec![
        PageScope::ChannelGroups {
            region: "us-east-1",
        },
        PageScope::ChannelGroups {
            region: "eu-west-1",
        },
        PageScope::Channels {
            region: "us-east-1",
            channel_group: "grp",
        },
        PageScope::OriginEndpoints {
            region: "us-east-1",
            channel_group: "grp",
            channel: "chan",
        },
        PageScope::HarvestJobs {
            region: "us-east-1",
            channel_group: "grp",
        },
    ]
}

#[test]
fn a_page_token_round_trips_the_name_it_stopped_after() {
    for scope in page_scopes() {
        for name in ["a", "endpoint-1", "A_long_Name-with-9-digits"] {
            let token = page_token(scope, name);
            assert_eq!(
                page_resume_after(scope, &token).as_deref(),
                Some(name),
                "case {scope:?}/{name:?}: the token {token:?} must decode back to the name"
            );
        }
    }
}

#[test]
fn a_token_this_service_did_not_issue_does_not_decode() {
    let scope = PageScope::ChannelGroups {
        region: "us-east-1",
    };
    let issued = page_token(scope, "grp");
    // Tokens differing in FORM, none of them one this service issued: prose, non-hex
    // characters, an odd-length hex run, a base64-shaped string, a bare hex run that
    // decodes to a name but carries no binding digest, a digest with no cursor behind
    // it, and an issued token with its cursor truncated.
    for token in [
        "not-a-token",
        "zzzz",
        "abc",
        "eyJrZXkiOiAidmFsdWUifQ==",
        "6d",
        &issued[..PAGE_TOKEN_DIGEST_LEN],
        &issued[..issued.len() - 2],
    ] {
        assert!(
            page_resume_after(scope, token).is_none(),
            "case {token:?}: a token this service did not issue must not decode"
        );
    }
    // And a token this service DID issue, for another of its collections: the digest
    // binds the cursor to the collection, so it is not readable outside it.
    for other in page_scopes().into_iter().skip(1) {
        let token = page_token(other, "grp");
        assert!(
            page_resume_after(scope, &token).is_none(),
            "case {other:?}: a token issued for another collection must not decode, \
                 got {:?}",
            page_resume_after(scope, &token)
        );
    }
}

#[test]
fn a_policy_document_is_a_json_object_with_a_statement() {
    for accepted in [
        r#"{"Statement":[]}"#,
        r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow"}]}"#,
        "{\n  \"Statement\": {\"Effect\": \"Deny\"}\n}",
    ] {
        assert!(
            is_policy_document(accepted),
            "case {accepted:?}: expected a valid policy document"
        );
    }
    for refused in [
        "",
        "not json at all",
        r#"{"Statement":[]"#,
        r#"[{"Statement":[]}]"#,
        r#""{\"Statement\":[]}""#,
        r#"{"Version":"2012-10-17"}"#,
    ] {
        assert!(
            !is_policy_document(refused),
            "case {refused:?}: expected to be refused as a policy document"
        );
    }
}

#[test]
fn an_arn_pattern_matches_the_way_iam_resource_patterns_do() {
    // `*` is any run of characters (including none) and `?` is exactly one; the match
    // is anchored at both ends.
    let arn = "arn:aws:mediapackagev2:us-west-2:000000000000:channelGroup/g/channel/c\
                   /originEndpoint/e";
    for pattern in [
        arn,
        "*",
        "arn:aws:mediapackagev2:*",
        "arn:aws:mediapackagev2:us-west-2:000000000000:channelGroup/g/channel/c*",
        "arn:*:mediapackagev2:*:*:channelGroup/g/*/originEndpoint/e",
        "arn:aws:mediapackagev2:us-west-?:000000000000:channelGroup/g/channel/c\
             /originEndpoint/e",
    ] {
        assert!(
            arn_pattern_matches(pattern, arn),
            "case {pattern:?}: expected it to match {arn}"
        );
    }
    for pattern in [
        "arn:aws:mediapackagev2:us-west-2:000000000000:channelGroup/g/channel/c\
             /originEndpoint/other",
        "arn:aws:s3:*",
        "arn:aws:mediapackagev2:us-west-2:000000000000:channelGroup/g",
        // `?` is exactly one character, so it cannot swallow a whole Region.
        "arn:aws:mediapackagev2:?:000000000000:channelGroup/g/channel/c\
             /originEndpoint/e",
    ] {
        assert!(
            !arn_pattern_matches(pattern, arn),
            "case {pattern:?}: expected it NOT to match {arn}"
        );
    }
}

/// An action pattern takes the same wildcards a resource pattern does and is compared
/// without regard to case, so adding a `*` to a name can only widen what it covers and
/// the case a document spells an action in never decides anything.
#[test]
fn an_action_pattern_matches_the_way_iam_action_patterns_do() {
    let action = "mediapackagev2:GetObject";
    for pattern in [
        action,
        // Case is not part of an action comparison, with or without a wildcard.
        "mediapackagev2:getobject",
        "MEDIAPACKAGEV2:GETOBJECT",
        "mediapackagev2:getobject*",
        "MEDIAPACKAGEV2:GETOBJECT*",
        // `*` is any run of characters, anywhere in the pattern, and `?` is exactly one.
        "mediapackagev2:get*",
        "mediapackagev2:*object",
        "mediapackagev2:?etobject",
        "mediapackagev2:*",
        "*",
    ] {
        assert!(
            action_name_matches(pattern, action),
            "case {pattern:?}: expected it to cover {action}"
        );
    }
    for pattern in [
        // Anchored at both ends: neither a longer nor a shorter name covers it.
        "mediapackagev2:getobjects",
        "mediapackagev2:getobjec",
        "mediapackagev2:getobjectx*",
        // `?` stands for exactly one character, so it covers neither none nor many.
        "mediapackagev2:getobject?",
        "mediapackagev2:?",
        // Another action, and another service's.
        "mediapackagev2:getheadobject*",
        "s3:*",
    ] {
        assert!(
            !action_name_matches(pattern, action),
            "case {pattern:?}: expected it NOT to cover {action}"
        );
    }
}

#[test]
fn an_anonymous_grant_needs_an_effect_an_action_a_principal_and_a_reachable_resource() {
    let arn = "arn:aws:mediapackagev2:us-west-2:000000000000:channelGroup/g/channel/c\
                   /originEndpoint/e";
    let action = "mediapackagev2:GetObject";
    let statement = |members: &str| format!("{{\"Statement\":[{members}]}}");

    for granting in [
        r#"{"Effect":"Allow","Principal":"*","Action":"mediapackagev2:GetObject"}"#,
        r#"{"Effect":"Allow","Principal":{"AWS":"*"},"Action":["mediapackagev2:*"]}"#,
        r#"{"Effect":"Allow","Principal":"*","Action":"*","Resource":"*"}"#,
    ] {
        assert!(
            policy_allows_anonymous(&statement(granting), action, arn),
            "case {granting:?}: expected an anonymous grant"
        );
    }
    for refusing in [
        // A named principal is not the anonymous one.
        r#"{"Effect":"Allow","Principal":{"AWS":"arn:aws:iam::000000000000:root"},
                 "Action":"mediapackagev2:GetObject"}"#,
        // A different action.
        r#"{"Effect":"Allow","Principal":"*","Action":"mediapackagev2:PutObject"}"#,
        // A resource this request does not address.
        r#"{"Effect":"Allow","Principal":"*","Action":"mediapackagev2:GetObject",
                 "Resource":"arn:aws:mediapackagev2:us-west-2:000000000000:channelGroup/other"}"#,
        // A member the evaluator cannot judge: it must not grant past it.
        r#"{"Effect":"Allow","Principal":"*","Action":"mediapackagev2:GetObject",
                 "Condition":{"Bool":{"aws:SecureTransport":"true"}}}"#,
        r#"{"Effect":"Deny","Principal":"*","Action":"mediapackagev2:GetObject"}"#,
    ] {
        assert!(
            !policy_allows_anonymous(&statement(refusing), action, arn),
            "case {refusing:?}: expected no anonymous grant"
        );
    }
    // Deny beats Allow, whichever order they are written in.
    let both = r#"{"Effect":"Allow","Principal":"*","Action":"mediapackagev2:GetObject"},
             {"Effect":"Deny","Principal":"*","Action":"mediapackagev2:GetObject"}"#;
    assert!(
        !policy_allows_anonymous(&statement(both), action, arn),
        "a Deny of the same action must beat the Allow"
    );
}

/// Which statements an authenticated caller's push is refused by: one aimed at everyone,
/// at the principal this emulator's credential speaks for, or at the account that
/// principal belongs to reaches it, while one aimed at another identity, at another
/// action, or stated as an `Allow` does not.
#[test]
fn an_explicit_deny_reaches_the_principal_a_verified_credential_speaks_for() {
    let arn = "arn:aws:mediapackagev2:us-west-2:000000000000:channelGroup/g/channel/c";
    let action = "mediapackagev2:PutObject";
    let document = |members: &str| format!("{{\"Statement\":[{members}]}}");
    let account = ::engine::emulator_account_id();
    let caller = ::service_common::caller_principal::ambient_user_arn();

    // (the statement, whether it refuses this caller's request for `action` on `arn`).
    let rows: Vec<(String, bool)> = vec![
        (
            format!(r#"{{"Effect":"Deny","Principal":"*","Action":"{action}"}}"#),
            true,
        ),
        (
            format!(r#"{{"Effect":"Deny","Principal":{{"AWS":"{caller}"}},"Action":"{action}"}}"#),
            true,
        ),
        (
            format!(
                r#"{{"Effect":"Deny","Principal":{{"AWS":"arn:aws:iam::{account}:root"}},
                     "Action":"{action}"}}"#
            ),
            true,
        ),
        (
            format!(r#"{{"Effect":"Deny","Principal":{{"AWS":"{account}"}},"Action":"{action}"}}"#),
            true,
        ),
        // Another identity of the same account is not this caller.
        (
            format!(
                r#"{{"Effect":"Deny","Principal":{{"AWS":"arn:aws:iam::{account}:role/other"}},
                     "Action":"{action}"}}"#
            ),
            false,
        ),
        (
            format!(
                r#"{{"Effect":"Deny","Principal":{{"AWS":"arn:aws:iam::123456789012:role/r"}},
                     "Action":"{action}"}}"#
            ),
            false,
        ),
        (
            format!(
                r#"{{"Effect":"Deny","Principal":{{"Service":"cloudfront.amazonaws.com"}},
                     "Action":"{action}"}}"#
            ),
            false,
        ),
        (
            r#"{"Effect":"Deny","Principal":"*","Action":"mediapackagev2:GetObject"}"#.to_string(),
            false,
        ),
        (
            format!(r#"{{"Effect":"Allow","Principal":"*","Action":"{action}"}}"#),
            false,
        ),
    ];
    for (statement, expected) in rows {
        let policy = document(&statement);
        let denied = policy_denies_authenticated_caller(&policy, action, arn);
        assert_eq!(
            denied, expected,
            "case {statement:?}: expected the deny to reach this caller = {expected}, got \
             {denied}"
        );
    }
}

#[test]
fn an_etag_separates_fields() {
    assert_ne!(
        etag(&["a".to_string(), "bc".to_string()]),
        etag(&["ab".to_string(), "c".to_string()]),
        "field boundaries must be part of the digest"
    );
}

#[test]
fn materialization_fills_only_what_the_caller_left_out() {
    // The DVB toggle is submitted UNSELECTED, the opposite of the value the service
    // applies to a request that leaves it out, so a submitted toggle that survived and a
    // default that was filled in cannot look alike here.
    let submitted = Segment {
        segment_duration_seconds: Some(12),
        ts_include_dvb_subtitles: Some(false),
        ..Segment::default()
    };
    // On a channel whose output locking mode carries no output-timestamp mode, so the
    // member stays absent; the carrying case is the table in
    // `tests/all/segment_output_timestamp_mode.rs`.
    let materialized = materialized_segment(
        Some(submitted),
        SegmentContext {
            channel_output_locking_mode: Some(DEFAULT_OUTPUT_LOCKING_MODE),
            container_type: "TS",
            endpoint_arn: &origin_endpoint_arn("us-west-2", "group", "channel", "endpoint"),
            channel_input_type: DEFAULT_INPUT_TYPE,
        },
    );
    assert_eq!(
        materialized.segment_duration_seconds,
        Some(12),
        "a submitted duration must survive materialization"
    );
    assert_eq!(
        materialized.ts_include_dvb_subtitles,
        Some(false),
        "a submitted toggle must survive materialization, even when it names the state the \
         service's own value is the opposite of"
    );
    assert_eq!(
        materialized.segment_name.as_deref(),
        Some(DEFAULT_SEGMENT_NAME),
        "an omitted segment name must come out as the service's default"
    );
    assert!(
        materialized.scte.is_none()
            && materialized.encryption.is_none()
            && materialized.output_timestamp_mode.is_none(),
        "materialization must not invent members the service reports only when configured"
    );
}

#[test]
fn the_ingest_host_shares_the_groups_dns() {
    let egress = egress_domain("us-west-2", "group");
    let endpoints = ingest_endpoints(&egress, "us-west-2", "group", "channel", DEFAULT_INPUT_TYPE);
    let suffix = egress.split_once(".egress.").expect("an egress label").1;
    assert!(
        !endpoints.is_empty(),
        "a channel that receives ingest must publish ingest endpoints"
    );
    for endpoint in &endpoints {
        let url = endpoint.url.as_deref().expect("an ingest url");
        assert!(
            url.contains(suffix),
            "ingest url {url} must share the group's DNS suffix {suffix}"
        );
    }
    assert!(
        ingest_endpoints(&egress, "us-west-2", "group", "channel", INPUT_TYPE_MULTIVIEW).is_empty(),
        "a channel that receives no ingest of its own must publish no ingest endpoint"
    );
}

/// One restricted channel member: how a request carries it, and the
/// `ValidationExceptionType` each value of the model's `InputType` enum refuses it with
/// (`None` where that input type may carry the member), in [`INPUT_TYPE_CATALOG`] order.
struct RestrictedMember {
    label: &'static str,
    carry: fn(&mut SubmittedChannelMembers),
    refused_as: [Option<&'static str>; INPUT_TYPE_CATALOG.len()],
}

/// The model's whole `InputType` enum, as the generated catalogue of its values states it
/// (`INPUT_TYPE_VALUES` in `ops::types`, from
/// `smithy_query(query="shape", shape="InputType")`): HLS | CMAF | MULTIVIEW.
const INPUT_TYPE_CATALOG: [&str; 3] = ["HLS", "CMAF", INPUT_TYPE_MULTIVIEW];

/// Every restricted channel member against every input type: the model names one
/// discriminator per (member, offending input type) combination, and the one it names for
/// the input type that composites its video from other channels is the multiview-specific
/// value wherever the enum declares one.
fn restricted_members() -> Vec<RestrictedMember> {
    vec![
        RestrictedMember {
            label: "output locking mode",
            carry: |present| present.output_locking_mode = true,
            refused_as: [
                Some("ONLY_CMAF_INPUT_TYPE_ALLOW_OUTPUT_LOCKING_MODE"),
                None,
                None,
            ],
        },
        RestrictedMember {
            label: "MQCS input switching",
            carry: |present| present.mqcs_input_switching = true,
            refused_as: [
                Some("ONLY_CMAF_INPUT_TYPE_ALLOW_MQCS_INPUT_SWITCHING"),
                None,
                Some(VALIDATION_MULTIVIEW_INPUT_SWITCH_NOT_ALLOWED),
            ],
        },
        RestrictedMember {
            label: "a preferred input",
            carry: |present| present.preferred_input = true,
            refused_as: [
                Some("ONLY_CMAF_INPUT_TYPE_ALLOW_PREFERRED_INPUT_CONFIGURATION"),
                None,
                // The same block as MQCS input switching, for which the enum names ONE
                // multiview value covering both of its members.
                Some(VALIDATION_MULTIVIEW_INPUT_SWITCH_NOT_ALLOWED),
            ],
        },
        RestrictedMember {
            label: "CMSD publication",
            carry: |present| present.publish_mqcs = true,
            refused_as: [
                Some("ONLY_CMAF_INPUT_TYPE_ALLOW_MQCS_OUTPUT_CONFIGURATION"),
                None,
                Some(VALIDATION_MULTIVIEW_OUTPUT_HEADER_NOT_ALLOWED),
            ],
        },
        RestrictedMember {
            label: "a multiview configuration",
            carry: |present| present.multiview_configuration = true,
            refused_as: [
                Some("MULTIVIEW_CONFIGURATION_NOT_ALLOWED"),
                Some("MULTIVIEW_CONFIGURATION_NOT_ALLOWED"),
                None,
            ],
        },
        RestrictedMember {
            label: "no restricted member at all",
            carry: |_| {},
            refused_as: [None, None, None],
        },
    ]
}

/// A member the model restricts to particular `InputType`s is refused on every other
/// input type, with the discriminator the model names for THAT input type — and
/// `CreateChannel` and `UpdateChannel` read the SAME table, so the two cannot disagree
/// about it.
///
/// The whole matrix: every restricted member against every value of the model's
/// `InputType` enum.
#[test]
fn a_member_is_refused_on_an_input_type_that_may_not_carry_it() {
    let mut catalog = INPUT_TYPE_CATALOG;
    catalog.sort_unstable();
    let mut modelled = crate::ops::types::INPUT_TYPE_VALUES.to_vec();
    modelled.sort_unstable();
    assert_eq!(
        catalog.as_slice(),
        modelled.as_slice(),
        "the rows must span the model's whole InputType enum, got {catalog:?}"
    );

    for member in restricted_members() {
        for (input_type, expected) in INPUT_TYPE_CATALOG.iter().zip(member.refused_as) {
            let label = format!("{} on {input_type}", member.label);
            let mut submitted = SubmittedChannelMembers::default();
            (member.carry)(&mut submitted);
            let violation = channel_input_type_violation(submitted, input_type);
            match expected {
                Some(expected) => {
                    let violation = violation.unwrap_or_else(|| {
                        panic!("case {label:?}: expected a refusal, got none")
                    });
                    assert_eq!(
                        violation.validation_exception_type.as_deref(),
                        Some(expected),
                        "case {label:?}: expected {expected}, got {violation:?}"
                    );
                    assert!(
                        crate::ops::types::VALIDATION_EXCEPTION_TYPE_VALUES.contains(&expected),
                        "case {label:?}: {expected} must be a value of the model's own \
                         ValidationExceptionType enum"
                    );
                    assert!(
                        violation
                            .message
                            .as_deref()
                            .unwrap_or_default()
                            .starts_with("Validation error encountered at request"),
                        "case {label:?}: expected this service's message form, got {:?}",
                        violation.message
                    );
                }
                None => assert!(
                    violation.is_none(),
                    "case {label:?}: expected no refusal, got {violation:?}"
                ),
            }
        }
    }
}

/// The two discriminators the model names for the input type that composites its video
/// from other channels are reachable, and each belongs to the block it names: a request
/// that carries BOTH restricted blocks on such a channel is refused with the input-switch
/// value, and one that carries the output-header block alone with the output-header value.
///
/// Neither value may be answered for any other input type: those name the `ONLY_CMAF_*`
/// value instead, which the matrix above pins row by row.
#[test]
fn the_multiview_discriminators_belong_to_the_blocks_they_name() {
    let both = SubmittedChannelMembers {
        mqcs_input_switching: true,
        preferred_input: true,
        publish_mqcs: true,
        ..SubmittedChannelMembers::default()
    };
    let header_only = SubmittedChannelMembers {
        publish_mqcs: true,
        ..SubmittedChannelMembers::default()
    };
    for (label, submitted, expected) in [
        (
            "both blocks",
            both,
            VALIDATION_MULTIVIEW_INPUT_SWITCH_NOT_ALLOWED,
        ),
        (
            "the output header block alone",
            header_only,
            VALIDATION_MULTIVIEW_OUTPUT_HEADER_NOT_ALLOWED,
        ),
    ] {
        let violation = channel_input_type_violation(submitted, INPUT_TYPE_MULTIVIEW)
            .unwrap_or_else(|| panic!("case {label:?}: expected a refusal, got none"));
        assert_eq!(
            violation.validation_exception_type.as_deref(),
            Some(expected),
            "case {label:?}: expected {expected}, got {violation:?}"
        );
    }
}

/// A VALUE an input type that CARRIES a member may not take is refused on that input
/// type and accepted on the ones the restriction does not name — the whole
/// `InputType` enum against the whole `OutputLockingMode` enum, plus the absent case.
///
/// The catalogues are the model's own
/// (`smithy_query(query="shape", shape="InputType,OutputLockingMode")`): `InputType`
/// is HLS | CMAF | MULTIVIEW and `OutputLockingMode` is EPOCH_LOCKED |
/// NON_EPOCH_LOCKED.
#[test]
fn a_value_an_input_type_may_not_take_is_refused_on_that_input_type() {
    for input_type in ["HLS", "CMAF", INPUT_TYPE_MULTIVIEW] {
        for submitted in [None, Some(DEFAULT_OUTPUT_LOCKING_MODE), Some("NON_EPOCH_LOCKED")] {
            let label = format!("{input_type} with {submitted:?}");
            let violation = channel_output_locking_mode_value_violation(submitted, input_type);
            let refused = submitted == Some(MULTIVIEW_REFUSED_OUTPUT_LOCKING_MODE)
                && input_type == INPUT_TYPE_MULTIVIEW;
            assert_eq!(
                violation.is_some(),
                refused,
                "case {label:?}: this combination being refused is {refused}, got \
                     {violation:?}"
            );
            let Some(violation) = violation else { continue };
            assert_eq!(
                violation.validation_exception_type.as_deref(),
                Some(VALIDATION_MULTIVIEW_INPUT_TYPE_WITH_NON_EPOCH_LOCKED),
                "case {label:?}: expected \
                     {VALIDATION_MULTIVIEW_INPUT_TYPE_WITH_NON_EPOCH_LOCKED}, got \
                     {violation:?}"
            );
            let message = violation.message.as_deref().unwrap_or_default();
            assert!(
                message.starts_with(&format!(
                    "Validation error encountered at request.{OUTPUT_LOCKING_MODE_MEMBER}:"
                )),
                "case {label:?}: expected this service's message form at the member \
                     the refusal is about, got {message:?}"
            );
        }
    }
}

/// An endpoint member the model restricts to particular parent-channel input types is
/// materialised only under a channel whose input type may carry it: the documented
/// default is applied there and withheld everywhere else, and a SUBMITTED value is
/// refused where the member may not be carried — both read off the one allowed-input-type
/// list, so they cannot disagree.
///
/// The input-type catalogue is the model's own `InputType` enum
/// (`smithy_query(query="shape", shape="InputType")` — HLS | CMAF | MULTIVIEW), and the
/// submitted modes are the whole `StreamNameOutputMode` enum.
#[test]
fn a_restricted_endpoint_member_is_materialised_only_where_it_may_be_carried() {
    for input_type in ["HLS", "CMAF", "MULTIVIEW"] {
        let carries = input_type_carries_stream_name_output_mode(input_type);
        for submitted in [None, Some("INDEX"), Some("PASSTHROUGH_NAME")] {
            let label = format!("{input_type} with {submitted:?}");
            let stored = materialized_stream_name_output_mode(
                submitted.map(str::to_string),
                input_type,
            );
            let expected = if carries {
                Some(submitted.unwrap_or(DEFAULT_STREAM_NAME_OUTPUT_MODE).to_string())
            } else {
                None
            };
            assert_eq!(
                stored, expected,
                "case {label:?}: expected {expected:?}, got {stored:?}"
            );

            let violation = stream_name_output_mode_input_type_violation(submitted, input_type);
            match (submitted, carries) {
                (Some(_), false) => {
                    let violation = violation.unwrap_or_else(|| {
                        panic!("case {label:?}: expected a refusal, got none")
                    });
                    assert_eq!(
                        violation.validation_exception_type.as_deref(),
                        Some("ONLY_HLS_INPUT_TYPE_ALLOW_STREAM_NAME_OUTPUT_MODE"),
                        "case {label:?}: expected the input-type discriminator, got \
                             {violation:?}"
                    );
                }
                _ => assert!(
                    violation.is_none(),
                    "case {label:?}: expected no refusal, got {violation:?}"
                ),
            }
        }
    }
}

/// A stored channel record, as the baseline of the tables below.
fn sample_channel() -> Channel {
    let at = now();
    let input_type = materialized_input_type(None);
    Channel {
        name: "channel".to_string(),
        group_name: "group".to_string(),
        arn: channel_arn("us-west-2", "group", "channel"),
        description: None,
        ingest_endpoints: ingest_endpoints(
            "host.example",
            "us-west-2",
            "group",
            "channel",
            &input_type,
        ),
        input_switch_configuration: materialized_input_switch_configuration(None),
        output_header_configuration: materialized_output_header_configuration(None),
        multiview_configuration: None,
        output_locking_mode: materialized_output_locking_mode(None, &input_type),
        input_type,
        created_at: at,
        modified_at: at,
        reset_at: None,
        version: 1,
        etag: String::new(),
        tags: HashMap::new(),
        client_token: None,
        fingerprint: String::new(),
        policy: None,
        ingested_objects: BTreeMap::new(),
        origin_endpoints: BTreeMap::new(),
    }
}

/// The entity tag a channel record is stored under, through the one derivation
/// [`Channel::recompute_etag`] is.
fn channel_etag(channel: &Channel) -> String {
    let mut derived = channel.clone();
    derived.recompute_etag();
    derived.etag
}

/// A multiview configuration carrying the sources and layouts named.
fn multiview(sources: &[&str], layouts: &[&str]) -> MultiviewConfiguration {
    MultiviewConfiguration {
        available_sources: sources.iter().map(|source| source.to_string()).collect(),
        available_layouts: layouts.iter().map(|layout| layout.to_string()).collect(),
    }
}

/// One row of the per-member ETag table: the member's name, and the mutation that
/// changes it on a channel record. A `fn` pointer rather than a closure, so a row
/// carries no captured state.
type ChannelMutation = (&'static str, fn(&mut Channel));

/// One row per member a `Create*` or an `Update*` writes on a channel.
#[test]
fn a_change_to_any_member_of_a_channel_moves_its_entity_tag() {
    let baseline = sample_channel();
    // The layouts come from the model's `MultiviewLayoutType` enum
    // (`MULTIVIEW_LAYOUT_TYPE_VALUES`).
    let mutations: [ChannelMutation; 11] = [
        ("arn", |c| {
            c.arn = channel_arn("us-west-2", "group", "other")
        }),
        ("description", |c| c.description = Some("a".to_string())),
        ("input_type", |c| c.input_type = "CMAF".to_string()),
        ("output_locking_mode", |c| {
            c.output_locking_mode = Some(DEFAULT_OUTPUT_LOCKING_MODE.to_string())
        }),
        // A channel under an input type that may not carry the member has no mode at
        // all, which is a different record from one that carries a mode — which is the
        // row above, the baseline being such a channel.
        ("output_locking_mode value", |c| {
            c.output_locking_mode = Some("NON_EPOCH_LOCKED".to_string())
        }),
        ("input_switch_configuration.mqcs_input_switching", |c| {
            c.input_switch_configuration.mqcs_input_switching = Some(true)
        }),
        ("input_switch_configuration.preferred_input", |c| {
            c.input_switch_configuration.preferred_input = Some(1)
        }),
        ("output_header_configuration.publish_mqcs", |c| {
            c.output_header_configuration.publish_mqcs = Some(true)
        }),
        ("multiview_configuration", |c| {
            c.multiview_configuration = Some(multiview(&["source-a"], &["LAYOUT_2EH"]))
        }),
        ("tags", |c| {
            c.tags.insert("team".to_string(), "video".to_string());
        }),
        ("version", |c| c.version = 2),
    ];
    for (member, mutate) in mutations {
        let mut mutated = baseline.clone();
        mutate(&mut mutated);
        assert_ne!(
            channel_etag(&baseline),
            channel_etag(&mutated),
            "case {member:?}: changing a channel's {member} must move its entity tag"
        );
    }
    // Two channels that carry DIFFERENT modes are apart as well, not merely a channel
    // that carries one from a channel that carries none.
    let with_mode = |mode: &str| {
        let mut channel = sample_channel();
        channel.output_locking_mode = Some(mode.to_string());
        channel_etag(&channel)
    };
    let (default_mode, other_mode) = (
        with_mode(DEFAULT_OUTPUT_LOCKING_MODE),
        with_mode("NON_EPOCH_LOCKED"),
    );
    assert_ne!(
        default_mode, other_mode,
        "case \"two output locking modes\": channels differing in their mode must differ \
         in entity tag, got {default_mode:?} for both"
    );
    // The tag is a function of the CONTENT: the same content, built again, hashes the
    // same, so a create and a later update of an unchanged record agree on it.
    let twin = Channel {
        created_at: baseline.created_at,
        modified_at: baseline.modified_at,
        ..sample_channel()
    };
    assert_eq!(
        channel_etag(&baseline),
        channel_etag(&twin),
        "a record rebuilt with the same content must keep its entity tag"
    );
}

/// What one channel offers a multiview endpoint: its available sources, and its
/// available layouts.
type MultiviewOffer = (&'static [&'static str], &'static [&'static str]);

/// One row of the table below: the case, and the two offers it compares.
type MultiviewRow = (&'static str, MultiviewOffer, MultiviewOffer);

/// The multiview configuration reaches the digest by its CONTENT, not merely by its
/// presence: two channels offering different sources or layouts are different channels.
#[test]
fn two_channels_differing_only_in_their_multiview_configuration_differ_in_entity_tag() {
    let configured = |sources: &[&str], layouts: &[&str]| {
        let mut channel = sample_channel();
        channel.multiview_configuration = Some(multiview(sources, layouts));
        channel_etag(&channel)
    };
    // Each row is a pair of configurations that differ along one thing the rule
    // generalises over: a source's value, a list's length, its order, and the layouts
    // beside the sources. The layout values are the model's `MultiviewLayoutType`
    // (`MULTIVIEW_LAYOUT_TYPE_VALUES`).
    let rows: [MultiviewRow; 5] = [
        (
            "a source's value",
            (&["source-a"], &["LAYOUT_2EH"]),
            (&["source-b"], &["LAYOUT_2EH"]),
        ),
        (
            "how many sources",
            (&["source-a"], &["LAYOUT_2EH"]),
            (&["source-a", "source-b"], &["LAYOUT_2EH"]),
        ),
        (
            "the order of the sources",
            (&["source-a", "source-b"], &["LAYOUT_2EH"]),
            (&["source-b", "source-a"], &["LAYOUT_2EH"]),
        ),
        (
            "a layout's value",
            (&["source-a"], &["LAYOUT_2EH"]),
            (&["source-a"], &["LAYOUT_2PL"]),
        ),
        (
            "how many layouts",
            (&["source-a"], &["LAYOUT_2EH"]),
            (&["source-a"], &["LAYOUT_2EH", "LAYOUT_2PL"]),
        ),
    ];
    for (case, (one_sources, one_layouts), (other_sources, other_layouts)) in rows {
        let one = configured(one_sources, one_layouts);
        let other = configured(other_sources, other_layouts);
        assert_ne!(
            one, other,
            "case {case:?}: channels differing in their multiview configuration must \
             differ in entity tag, got {one:?} for both"
        );
        // And the same configuration, built again, still hashes the same.
        assert_eq!(
            one,
            configured(one_sources, one_layouts),
            "case {case:?}: the same configuration must keep its entity tag, got {one:?} \
             and {:?}",
            configured(one_sources, one_layouts)
        );
    }
    // A channel carrying no configuration at all is apart from one carrying an empty
    // one: the member is absent on a channel whose input type may not carry it.
    let absent = channel_etag(&sample_channel());
    assert_ne!(
        absent,
        configured(&[], &[]),
        "an absent multiview configuration must be apart from an empty one, got \
         {absent:?} for both"
    );
}

/// A stored origin-endpoint record, as the baseline of the table below.
fn sample_endpoint() -> OriginEndpoint {
    let at = now();
    OriginEndpoint {
        name: "endpoint".to_string(),
        channel_name: "channel".to_string(),
        group_name: "group".to_string(),
        arn: origin_endpoint_arn("us-west-2", "group", "channel", "endpoint"),
        container_type: "TS".to_string(),
        segment: materialized_segment(
            None,
            SegmentContext {
                channel_output_locking_mode: None,
                container_type: "TS",
                endpoint_arn: &origin_endpoint_arn("us-west-2", "group", "channel", "endpoint"),
                channel_input_type: DEFAULT_INPUT_TYPE,
            },
        ),
        description: None,
        startover_window_seconds: materialized_startover_window_seconds(
            None,
            DEFAULT_INPUT_TYPE,
        ),
        hls_manifests: Vec::new(),
        low_latency_hls_manifests: Vec::new(),
        dash_manifests: Vec::new(),
        mss_manifests: Vec::new(),
        force_endpoint_error_configuration: None,
        uri_separator: materialized_uri_separator(None),
        stream_name_output_mode: materialized_stream_name_output_mode(
            None,
            DEFAULT_INPUT_TYPE,
        ),
        created_at: at,
        modified_at: at,
        reset_at: None,
        version: 1,
        etag: String::new(),
        tags: HashMap::new(),
        client_token: None,
        fingerprint: String::new(),
        policy: None,
        harvest_jobs: BTreeMap::new(),
    }
}

/// One row of the per-member ETag table: the member's name, and the mutation that
/// changes it on an origin-endpoint record. A `fn` pointer rather than a closure, so
/// a row carries no captured state.
type EndpointMutation = (&'static str, fn(&mut OriginEndpoint));

/// One row per member an `Update*` or a `Create*` writes on an origin endpoint.
#[test]
fn a_change_to_any_member_of_an_origin_endpoint_moves_its_entity_tag() {
    let baseline = sample_endpoint();
    let mutations: [EndpointMutation; 12] = [
        ("container_type", |e| {
            e.container_type = "CMAF".to_string()
        }),
        ("description", |e| e.description = Some("a".to_string())),
        ("startover_window_seconds", |e| {
            e.startover_window_seconds = Some(1)
        }),
        ("segment", |e| {
            e.segment = Segment {
                segment_duration_seconds: Some(6),
                ..Segment::default()
            }
        }),
        ("hls_manifests", |e| {
            e.hls_manifests = vec![stored_hls_manifest(
                CreateHlsManifestConfiguration {
                    manifest_name: "m".to_string(),
                    ..CreateHlsManifestConfiguration::default()
                },
                ManifestLocation {
                    data_plane_authority: "host.example",
                    region: "us-west-2",
                    group: "group",
                    channel: "channel",
                    endpoint: "endpoint",
                },
            )]
        }),
        ("low_latency_hls_manifests", |e| {
            e.low_latency_hls_manifests = vec![GetLowLatencyHlsManifestConfiguration {
                manifest_name: "m".to_string(),
                ..GetLowLatencyHlsManifestConfiguration::default()
            }]
        }),
        ("dash_manifests", |e| {
            e.dash_manifests = vec![GetDashManifestConfiguration {
                manifest_name: "m".to_string(),
                ..GetDashManifestConfiguration::default()
            }]
        }),
        ("mss_manifests", |e| {
            e.mss_manifests = vec![GetMssManifestConfiguration {
                manifest_name: "m".to_string(),
                ..GetMssManifestConfiguration::default()
            }]
        }),
        ("force_endpoint_error_configuration", |e| {
            e.force_endpoint_error_configuration = Some(ForceEndpointErrorConfiguration {
                endpoint_error_conditions: Some(vec!["STALE_MANIFEST".to_string()]),
            })
        }),
        ("uri_separator", |e| {
            e.uri_separator = "HYPHEN".to_string()
        }),
        ("stream_name_output_mode", |e| {
            e.stream_name_output_mode = Some("PASSTHROUGH_NAME".to_string())
        }),
        // An endpoint under a channel that may not carry the member has no mode at
        // all, which is a different record from one that carries the default.
        ("stream_name_output_mode absent", |e| {
            e.stream_name_output_mode = None
        }),
    ];
    for (member, mutate) in mutations {
        let mut mutated = baseline.clone();
        mutate(&mut mutated);
        assert_ne!(
            origin_endpoint_etag(&baseline),
            origin_endpoint_etag(&mutated),
            "case {member:?}: changing an endpoint's {member} must move its entity tag"
        );
    }
    // The tag is a function of the CONTENT: the same content, built again, hashes
    // the same, so a create and a later update of an unchanged record agree on it.
    let twin = OriginEndpoint {
        created_at: baseline.created_at,
        modified_at: baseline.modified_at,
        ..sample_endpoint()
    };
    assert_eq!(
        origin_endpoint_etag(&baseline),
        origin_endpoint_etag(&twin),
        "a record rebuilt with the same content must keep its entity tag"
    );
}

/// One row of the table below: the member's name, and the change that moves it on a
/// submitted HLS manifest configuration.
type ManifestMutation = (&'static str, fn(&mut CreateHlsManifestConfiguration));

/// A manifest's own settings are part of the endpoint's content, so an endpoint that
/// differs only INSIDE one of its manifests — the name unchanged — carries another tag.
#[test]
fn a_change_inside_a_manifest_moves_an_origin_endpoints_entity_tag() {
    let location = || ManifestLocation {
        data_plane_authority: "host.example",
        region: "us-west-2",
        group: "group",
        channel: "channel",
        endpoint: "endpoint",
    };
    // Every row keeps the manifest NAME and changes one setting the create materialises
    // and the update rewrites.
    let submissions: [ManifestMutation; 4] = [
        ("manifest_window_seconds", |m| {
            m.manifest_window_seconds = Some(120)
        }),
        ("child_manifest_name", |m| {
            m.child_manifest_name = Some("child".to_string())
        }),
        ("program_date_time_interval_seconds", |m| {
            m.program_date_time_interval_seconds = Some(60)
        }),
        ("url_encode_child_manifest", |m| {
            m.url_encode_child_manifest = Some(true)
        }),
    ];
    let with_manifest = |submitted: CreateHlsManifestConfiguration| {
        let mut endpoint = sample_endpoint();
        endpoint.hls_manifests = vec![stored_hls_manifest(submitted, location())];
        origin_endpoint_etag(&endpoint)
    };
    let baseline_manifest = || CreateHlsManifestConfiguration {
        manifest_name: "index".to_string(),
        ..CreateHlsManifestConfiguration::default()
    };
    let baseline = with_manifest(baseline_manifest());
    for (member, change) in submissions {
        let mut submitted = baseline_manifest();
        change(&mut submitted);
        let changed = with_manifest(submitted);
        assert_ne!(
            baseline, changed,
            "case {member:?}: changing a manifest's {member} must move the endpoint's \
             entity tag, got {baseline:?} for both"
        );
    }
    // The same manifest, built again, still hashes the same.
    assert_eq!(
        baseline,
        with_manifest(baseline_manifest()),
        "an endpoint rebuilt with the same manifest must keep its entity tag, got \
         {baseline:?} and {:?}",
        with_manifest(baseline_manifest())
    );
}

/// A stored harvest-job record, as the baseline of the table below.
fn sample_harvest_job() -> HarvestJobRecord {
    let at = now();
    HarvestJobRecord {
        name: "job".to_string(),
        group_name: "group".to_string(),
        channel_name: "channel".to_string(),
        endpoint_name: "endpoint".to_string(),
        arn: harvest_job_arn("us-west-2", "group", "channel", "endpoint", "job"),
        description: None,
        harvested_manifests: HarvestedManifests {
            hls_manifests: Some(vec![crate::ops::types::HarvestedHlsManifest {
                manifest_name: "index".to_string(),
            }]),
            dash_manifests: None,
            low_latency_hls_manifests: None,
        },
        schedule_configuration: HarvesterScheduleConfiguration {
            start_time: ::aws_smithy_types::DateTime::from_secs(1_700_000_000),
            end_time: ::aws_smithy_types::DateTime::from_secs(1_700_000_600),
        },
        destination: Destination {
            s3_destination: crate::ops::types::S3DestinationConfig {
                bucket_name: "bucket".to_string(),
                destination_path: "path".to_string(),
            },
        },
        status: HARVEST_JOB_QUEUED.to_string(),
        error_message: None,
        created_at: at,
        modified_at: at,
        in_progress_at: at,
        version: 1,
        etag: String::new(),
        tags: HashMap::new(),
        client_token: None,
        fingerprint: String::new(),
    }
}

/// The entity tag a harvest-job record is stored under, through the one derivation
/// [`HarvestJobRecord::recompute_etag`] is.
fn harvest_job_etag(job: &HarvestJobRecord) -> String {
    let mut derived = job.clone();
    derived.recompute_etag();
    derived.etag
}

/// One row of the per-member ETag table of a harvest job.
type HarvestJobMutation = (&'static str, fn(&mut HarvestJobRecord));

/// One row per member the create writes on a harvest job, plus the two the job's own
/// progress writes.
#[test]
fn a_change_to_any_member_of_a_harvest_job_moves_its_entity_tag() {
    let baseline = sample_harvest_job();
    let mutations: [HarvestJobMutation; 8] = [
        ("arn", |j| {
            j.arn = harvest_job_arn("us-west-2", "group", "channel", "endpoint", "other")
        }),
        ("description", |j| j.description = Some("a".to_string())),
        ("harvested_manifests", |j| {
            j.harvested_manifests.hls_manifests = Some(vec![crate::ops::types::HarvestedHlsManifest {
                manifest_name: "backup".to_string(),
            }])
        }),
        ("schedule_configuration", |j| {
            j.schedule_configuration.end_time =
                ::aws_smithy_types::DateTime::from_secs(1_700_000_900)
        }),
        ("destination", |j| {
            j.destination.s3_destination.destination_path = "other".to_string()
        }),
        ("status", |j| {
            j.status = HARVEST_JOB_IN_PROGRESS.to_string()
        }),
        ("error_message", |j| {
            j.error_message = Some("a reason".to_string())
        }),
        ("version", |j| j.version = 2),
    ];
    for (member, mutate) in mutations {
        let mut mutated = baseline.clone();
        mutate(&mut mutated);
        assert_ne!(
            harvest_job_etag(&baseline),
            harvest_job_etag(&mutated),
            "case {member:?}: changing a job's {member} must move its entity tag"
        );
    }
    let twin = HarvestJobRecord {
        created_at: baseline.created_at,
        modified_at: baseline.modified_at,
        in_progress_at: baseline.in_progress_at,
        ..sample_harvest_job()
    };
    assert_eq!(
        harvest_job_etag(&baseline),
        harvest_job_etag(&twin),
        "a record rebuilt with the same content must keep its entity tag"
    );
}

#[test]
fn a_token_match_tells_a_retry_from_a_changed_request() {
    let stored = [("group-a", Some("token-1"), "fingerprint-a")];
    assert_eq!(
        match_client_token(Some("token-1"), "fingerprint-a", stored.into_iter()),
        TokenMatch::Replay("group-a".to_string()),
        "the same token with the same request must replay the stored resource"
    );
    assert_eq!(
        match_client_token(Some("token-1"), "fingerprint-b", stored.into_iter()),
        TokenMatch::Mismatch,
        "the same token with a changed request must be a parameter mismatch"
    );
    assert_eq!(
        match_client_token(Some("token-2"), "fingerprint-a", stored.into_iter()),
        TokenMatch::Fresh,
        "another token must not match a stored resource"
    );
    assert_eq!(
        match_client_token(None, "fingerprint-a", stored.into_iter()),
        TokenMatch::Fresh,
        "a request with no token can never be a replay"
    );
}

/// A tag map's fingerprint is a function of the MAP and injective in it: two maps share
/// it exactly when they hold the same keys with the same values, whatever characters those
/// carry.
///
/// The cases are maps a rendering that joined the pairs into one string could not tell
/// apart — they differ in where a key ends and a value begins, or in how many entries the
/// map holds — using only characters a request may carry (`TagKey` and `TagValue` have no
/// `@pattern` and no `@length` in this model, and the service's own tag rules bound only
/// their length and reserve the `aws:` key prefix). The `tests/all` suite
/// `tag_map_boundary_characters` drives the same class over the wire.
#[test]
fn a_tag_fingerprint_tells_two_different_tag_maps_apart() {
    let cases: Vec<(&str, HashMap<String, String>)> = vec![
        ("no tags at all", tags_of(&[])),
        ("an equals sign in the value", tags_of(&[("a", "b=c")])),
        ("the same characters, split at the key", tags_of(&[("a=b", "c")])),
        ("one entry holding a separator", tags_of(&[("k", "1\u{1f}z=9")])),
        ("two entries of the same characters", tags_of(&[("k", "1"), ("z", "9")])),
        ("an empty value under a key ending in `=`", tags_of(&[("t=", "")])),
        ("an equals sign as the whole value", tags_of(&[("t", "=")])),
        (
            "three entries folded into one value",
            tags_of(&[("a", "1\u{1f}b=2\u{1f}c=3")]),
        ),
        (
            "the same three as three entries",
            tags_of(&[("a", "1"), ("b", "2"), ("c", "3")]),
        ),
        ("a separator inside a key", tags_of(&[("x=\u{1f}y=z", "w")])),
        (
            "the same characters as two entries",
            tags_of(&[("x", ""), ("y=z", "w")]),
        ),
        ("non-ASCII, one entry", tags_of(&[("é", "1\u{1f}ü=2")])),
        ("non-ASCII, two entries", tags_of(&[("é", "1"), ("ü", "2")])),
    ];

    for (index, (label, tags)) in cases.iter().enumerate() {
        for (other_label, other) in cases.iter().skip(index + 1) {
            assert_ne!(
                tag_fingerprint(tags),
                tag_fingerprint(other),
                "case {label:?} vs {other_label:?}: two different tag maps must not share a \
                 fingerprint, both answered {}",
                tag_fingerprint(tags)
            );
        }
        // The same map, however it was built up, is the same map: the fingerprint depends
        // on the entries and never on the insertion order a `HashMap` iterates in.
        let mut rebuilt: HashMap<String, String> = HashMap::new();
        for (key, value) in tag_entries_in_canonical_order(tags).into_iter().rev() {
            rebuilt.insert(key.clone(), value.clone());
        }
        assert_eq!(
            tag_fingerprint(tags),
            tag_fingerprint(&rebuilt),
            "case {label:?}: the same tag map built in another order must keep its fingerprint"
        );
    }
}

/// `pairs` as the tag map the state module reads.
fn tags_of(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect()
}

#[test]
fn a_container_serves_only_its_own_manifest_families() {
    // Read off the model's `ValidationExceptionType`: TS serves the HLS families,
    // CMAF adds DASH, ISM serves MSS alone.
    for (container, family, refused) in [
        ("TS", ManifestFamily::Hls, false),
        ("TS", ManifestFamily::LowLatencyHls, false),
        ("TS", ManifestFamily::Dash, true),
        ("TS", ManifestFamily::Mss, true),
        ("CMAF", ManifestFamily::Hls, false),
        ("CMAF", ManifestFamily::LowLatencyHls, false),
        ("CMAF", ManifestFamily::Dash, false),
        ("CMAF", ManifestFamily::Mss, true),
        ("ISM", ManifestFamily::Hls, true),
        ("ISM", ManifestFamily::LowLatencyHls, true),
        ("ISM", ManifestFamily::Dash, true),
        ("ISM", ManifestFamily::Mss, false),
    ] {
        let conflict = container_manifest_conflict(container, family);
        assert_eq!(
            conflict.is_some(),
            refused,
            "case {container} + {family:?}: expected refused={refused}, got {conflict:?}"
        );
    }
}
