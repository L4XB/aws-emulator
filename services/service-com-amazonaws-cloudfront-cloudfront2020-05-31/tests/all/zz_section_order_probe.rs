// SPDX-License-Identifier: CC0-1.0

//! A field-level encryption configuration's two mapping sections are read by member NAME, in
//! whatever order the request document states them — end to end over HTTP.
//!
//! RULE: restXml binds a structure's members by element name, so the order a request document
//! states `FieldLevelEncryptionConfig`'s members in is no part of the values it submits
//! (`smithy_query(query="shape",shape="FieldLevelEncryptionConfig")` declares
//! `CallerReference`, `Comment`, `QueryArgProfileConfig` and `ContentTypeProfileConfig`, none of
//! them order-sensitive): the create's answer reports each section's own mappings and the
//! content type section's own `@required` forwarding flag, whichever section the document
//! happens to state first.
//!
//! This is what separates a configuration READ from one whose sections were matched by
//! position: the rows below state the two sections in both orders, submit the two flags at
//! OPPOSITE settings and map a differently named thing in each, so a positional match would
//! report the content type section carrying the query argument section's flag — and each
//! section carrying the other's wrapper — and fail here. The query argument section's own flag
//! is not a positional read either way: it is the configuration's one posture towards a request
//! whose profile cannot be resolved, which is the content type section's setting
//! (`crate::field_level_encryption_config_lifecycle::Config::forwards_unresolvable`).
//!
//! The harness (the router, the request helper and the profile the mappings point at) is the
//! configuration suites', reused rather than copied.

use crate::distribution_lifecycle::{call, emulator, Answer, API_VERSION};
use crate::field_level_encryption_profile_lifecycle::store_profile;

/// The content type the mapping covers: the one body layout field-level encryption reads
/// fields out of.
const FORM_CONTENT_TYPE: &str = "application/x-www-form-urlencoded";

/// The `QueryArgProfileConfig` every row submits: the flag OFF beside one mapping.
fn query_arg_section(profile: &str) -> String {
    format!(
        "<QueryArgProfileConfig><ForwardWhenQueryArgProfileIsUnknown>false\
         </ForwardWhenQueryArgProfileIsUnknown><QueryArgProfiles><Quantity>1</Quantity>\
         <Items><QueryArgProfile><QueryArg>fle-profile</QueryArg><ProfileId>{profile}</ProfileId>\
         </QueryArgProfile></Items></QueryArgProfiles></QueryArgProfileConfig>"
    )
}

/// The `ContentTypeProfileConfig` every row submits: the flag ON — the OPPOSITE setting of the
/// section beside it — over one mapping naming the same profile.
fn content_type_section(profile: &str) -> String {
    format!(
        "<ContentTypeProfileConfig><ForwardWhenContentTypeIsUnknown>true\
         </ForwardWhenContentTypeIsUnknown><ContentTypeProfiles><Quantity>1</Quantity>\
         <Items><ContentTypeProfile><Format>URLEncoded</Format><ProfileId>{profile}</ProfileId>\
         <ContentType>{FORM_CONTENT_TYPE}</ContentType></ContentTypeProfile>\
         </Items></ContentTypeProfiles></ContentTypeProfileConfig>"
    )
}

/// The `FieldLevelEncryptionConfig` document one row submits, with its two sections in the
/// order `sections` states them.
fn document(reference: &str, sections: &str) -> String {
    format!(
        "<FieldLevelEncryptionConfig \
         xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <CallerReference>{reference}</CallerReference><Comment>section order</Comment>\
         {sections}</FieldLevelEncryptionConfig>"
    )
}

/// Assert that the configuration `answer` carries the content type section's own submitted flag
/// and the posture that section decides, beside each section's own mappings.
fn assert_flags(answer: &Answer, case: &str) {
    assert_eq!(
        answer.status, 201,
        "case {case:?}: expected HTTP 201 from CreateFieldLevelEncryptionConfig, got {} with {}",
        answer.status, answer.raw
    );
    let config = answer
        .root()
        .descendant("FieldLevelEncryptionConfig")
        .unwrap_or_else(|| panic!("case {case:?}: expected a configuration in {}", answer.raw));
    for (member, expected) in [
        // The posture the content type section states (`true`), not the `false` the query
        // argument section submitted.
        ("QueryArgProfileConfig/ForwardWhenQueryArgProfileIsUnknown", "true"),
        ("ContentTypeProfileConfig/ForwardWhenContentTypeIsUnknown", "true"),
    ] {
        let actual = config.text_at(member);
        assert_eq!(
            actual,
            Some(expected),
            "case {case:?}: expected {member} {expected}, got {actual:?} in {}",
            answer.raw
        );
    }
    // The mappings travel beside the flags, so a document whose sections were matched by
    // position would also report the wrong wrapper under each section.
    for (member, expected) in [
        ("QueryArgProfileConfig/QueryArgProfiles/Items/QueryArgProfile/QueryArg", "fle-profile"),
        (
            "ContentTypeProfileConfig/ContentTypeProfiles/Items/ContentTypeProfile/ContentType",
            FORM_CONTENT_TYPE,
        ),
    ] {
        let actual = config.text_at(member);
        assert_eq!(
            actual,
            Some(expected),
            "case {case:?}: expected {member} {expected:?}, got {actual:?} in {}",
            answer.raw
        );
    }
}

/// RULE: whichever order the two sections arrive in, each is read with its own mappings and the
/// content type section with its own submitted flag.
#[tokio::test]
async fn mapping_sections_are_read_by_name_whatever_order_the_document_states_them_in() {
    let router = emulator();
    let profile = store_profile(&router, "fle-section-order-profile").await;
    let query_arg = query_arg_section(&profile);
    let content_type = content_type_section(&profile);

    for (case, reference, sections) in [
        (
            "the sections in the model's declaration order",
            "fle-section-order-declared",
            format!("{query_arg}{content_type}"),
        ),
        (
            "the content type section stated BEFORE the query argument section",
            "fle-section-order-swapped",
            format!("{content_type}{query_arg}"),
        ),
    ] {
        let answer = call(
            &router,
            "POST",
            &format!("/{API_VERSION}/field-level-encryption"),
            Some(&document(reference, &sections)),
            None,
        )
        .await;
        assert_flags(&answer, case);
    }
}
