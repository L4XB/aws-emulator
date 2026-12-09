// SPDX-License-Identifier: CC0-1.0

//! The query argument-profile forwarding posture a field-level encryption configuration is
//! stored under is part of the STORED record, so the answer a REPEATED create gives under the
//! same caller reference reports it too — and a repeat that asks for a different record is
//! refused.
//!
//! RULE: `QueryArgProfileConfig$ForwardWhenQueryArgProfileIsUnknown` ("Flag to set if you want a
//! request to be forwarded to the origin even if the profile specified by the field-level
//! encryption query argument, fle-profile, is unknown",
//! `smithy_query(query="shape",shape="QueryArgProfileConfig")`) is a `@required` boolean with no
//! `@default` that states the configuration's ONE posture towards a request CloudFront cannot
//! resolve a profile for: the posture its content type section states — not forwarding for a
//! configuration that states no content type section — which the create answers, a repeat of a
//! request the service already stored included, and which the RECORD behind them carries. Which
//! configuration a request DESCRIBES is therefore the record it would leave behind: two requests
//! the record holds identically are the same request again, and two that would leave behind
//! different records describe two different configurations.
//!
//! What this adds to the flag suites beside it is the projection NO other suite reaches: the
//! answer `CreateFieldLevelEncryptionConfig` gives a repeat of a request it has already stored.
//! The second test is the other half of the same rule: a repeat whose content type section
//! states the OTHER posture describes a different configuration under a reference already taken
//! and is refused (`FieldLevelEncryptionConfigAlreadyExists`, 409), whatever its query argument
//! section maps — and the stored record survives unchanged.
//!
//! The rows differ along what the rule generalises over: both settings of the query argument
//! section's own flag, how many query arguments the stated section maps (none, one, three),
//! whether that section states its `QueryArgProfiles` wrapper at all, whether a content type
//! section is stated beside it and under which setting of its own flag, and whether a comment is
//! carried.
//!
//! Every assertion goes through the router, so each case exercises routing, restXml
//! (de)serialization, the handler, the persisted state and serialization — the same path a client
//! takes.
//!
//! The harness (the router, the request helpers, the configuration writer and the profile every
//! mapping points at) is the configuration suites', reused rather than copied.

use smithy_server_runtime::MultiServiceRouter;

use crate::distribution_lifecycle::{emulator, Answer};
use crate::field_level_encryption_config_lifecycle::{
    create_config, get_config_document, Config, ContentTypeMapping, QueryArgMapping, Section,
    FORM_CONTENT_TYPE,
};
use crate::field_level_encryption_profile_lifecycle::store_profile;

/// The configurations the rule is asserted over, every mapping pointing at the stored profile
/// `profile`.
///
/// Every row names a profile in one of its two sections, since a configuration naming none in
/// either is refused (`QueryArgProfileEmpty`, 400) and so has no stored flag to report.
fn rows(profile: &str) -> Vec<Config> {
    let mapped = |query_arg: &str| QueryArgMapping::new(query_arg, profile);
    let covering = |content_type: &str| {
        Some(vec![ContentTypeMapping::new(content_type, Some(profile))])
    };
    vec![
        Config::new(
            "one mapped query argument, the flag submitted off and no content type section",
            "fle-replay-one-off",
            Some("a configuration a client writes twice"),
            Some(Section::new(false, Some(vec![mapped("fle-profile")]))),
            None,
        ),
        Config::new(
            "one mapped query argument, the flag submitted on and no content type section",
            "fle-replay-one-on",
            Some("a configuration a client writes twice"),
            Some(Section::new(true, Some(vec![mapped("fle-profile")]))),
            None,
        ),
        Config::new(
            "three mapped query arguments, the flag submitted off beside a content type section",
            "fle-replay-three-off",
            None,
            Some(Section::new(
                false,
                Some(vec![
                    mapped("fle-profile"),
                    mapped("alt-profile"),
                    mapped("profile&arg"),
                ]),
            )),
            Some(Section::new(true, covering("text/html"))),
        ),
        Config::new(
            "a wrapper that maps nothing, the flag submitted on",
            "fle-replay-empty-on",
            Some(""),
            Some(Section::new(true, Some(Vec::new()))),
            Some(Section::new(false, covering(FORM_CONTENT_TYPE))),
        ),
        Config::new(
            "a section stating no wrapper at all, the flag submitted off",
            "fle-replay-no-wrapper-off",
            None,
            Some(Section::new(false, None)),
            Some(Section::new(true, covering(FORM_CONTENT_TYPE))),
        ),
    ]
}

/// The identity one create minted: the configuration's id and its version token.
fn minted(answer: &Answer, case: &str) -> (String, String) {
    let id = answer.root().text_at("Id").unwrap_or_default().to_string();
    assert!(
        !id.is_empty(),
        "case {case:?}: the create must mint an id, got {}",
        answer.raw
    );
    let etag = answer.header("etag").to_string();
    assert!(
        !etag.is_empty(),
        "case {case:?}: the create must hand back a version token, got {}",
        answer.raw
    );
    (id, etag)
}

/// Assert that `answer` — the answer of a CREATE, including one answering a repeat — carries a
/// configuration document reporting exactly the configuration `row` submitted.
fn assert_reports(answer: &Answer, row: &Config, context: &str) {
    let config = answer
        .root()
        .descendant("FieldLevelEncryptionConfig")
        .unwrap_or_else(|| {
            panic!(
                "case {:?} ({context}): expected a configuration in {}",
                row.case, answer.raw
            )
        });
    row.assert_submitted(config, context, &answer.raw);
}

/// Create `row` and assert the create answered 201 reporting the configuration it submitted.
async fn created(router: &MultiServiceRouter, row: &Config) -> (String, String) {
    let answer = create_config(router, &row.xml()).await;
    assert_eq!(
        answer.status, 201,
        "case {:?}: expected HTTP 201 from CreateFieldLevelEncryptionConfig, got {} with {}",
        row.case, answer.status, answer.raw
    );
    assert_reports(&answer, row, "the create's own answer");
    minted(&answer, &row.case)
}

/// RULE: a repeat of a create the service already stored mints nothing and is answered at the
/// stored record's identity and version, reporting the configuration the repeat submitted — while
/// the independent configuration read of the same record reports the record itself.
#[tokio::test]
async fn a_replayed_create_reports_the_flag_the_first_request_submitted() {
    let router = emulator();
    let profile = store_profile(&router, "fle-replay-flag-profile").await;

    for row in rows(&profile) {
        let (id, etag) = created(&router, &row).await;

        // The same request again: nothing is minted, so the answer can only come from the stored
        // record — reported at the id and the version the first create left behind.
        let replay = create_config(&router, &row.xml()).await;
        assert_eq!(
            replay.status, 201,
            "case {:?}: expected the replayed create to be answered, got {} with {}",
            row.case, replay.status, replay.raw
        );
        let replayed_id = replay.root().text_at("Id").map(str::to_string);
        assert_eq!(
            replayed_id.as_deref(),
            Some(id.as_str()),
            "case {:?}: expected the replay to report the stored id {id:?}, got {replayed_id:?} \
             in {}",
            row.case,
            replay.raw
        );
        assert_eq!(
            replay.header("etag"),
            etag,
            "case {:?}: expected the replay at the stored version {etag:?}, got {:?} in {}",
            row.case,
            replay.header("etag"),
            replay.raw
        );
        assert_reports(&replay, &row, "the answer to a replayed create");

        // ROUND TRIP: the configuration reader answers from the same record, so it reports the
        // same flag at the same version.
        let read = get_config_document(&router, &id).await;
        assert_eq!(
            read.status, 200,
            "case {:?}: expected HTTP 200 from GetFieldLevelEncryptionConfig, got {} with {}",
            row.case, read.status, read.raw
        );
        row.assert_matches(read.root(), "GetFieldLevelEncryptionConfig", &read.raw);
        assert_eq!(
            read.header("etag"),
            etag,
            "case {:?}: the configuration read answers at the version the create minted \
             ({etag:?}), got {:?} in {}",
            row.case,
            read.header("etag"),
            read.raw
        );
    }
}

/// RULE: which configuration a request describes is the RECORD it would leave behind, so a second
/// create under the same caller reference whose content type section states the other posture is
/// a different configuration — refused (409) — whatever its query argument section maps. The
/// stored record is left exactly as it was.
#[tokio::test]
async fn a_repeat_that_flips_the_flag_is_a_different_configuration() {
    let router = emulator();
    let profile = store_profile(&router, "fle-replay-flip-profile").await;

    for row in rows(&profile) {
        let (id, etag) = created(&router, &row).await;

        // The content type section at the other posture: a row that states none states one that
        // forwards, over a mapping naming the profile, since a configuration stating no content
        // type section is held not forwarding.
        let flipped = Config {
            content_type: Some(match row.content_type.clone() {
                Some(mut section) => {
                    section.forward_when_unknown = !section.forward_when_unknown;
                    section
                }
                None => Section::new(
                    true,
                    Some(vec![ContentTypeMapping::new(
                        FORM_CONTENT_TYPE,
                        Some(profile.as_str()),
                    )]),
                ),
            }),
            ..row.clone()
        };
        let answer = create_config(&router, &flipped.xml()).await;
        // The record carries the posture its configuration states, so moving that posture
        // describes a different configuration under a reference already taken.
        assert_eq!(
            answer.status, 409,
            "case {:?}: expected HTTP 409 for a repeat carrying the other posture, got {} with \
             {}",
            row.case, answer.status, answer.raw
        );
        assert_eq!(
            answer.error_code(),
            "FieldLevelEncryptionConfigAlreadyExists",
            "case {:?}: expected FieldLevelEncryptionConfigAlreadyExists, got {}",
            row.case,
            answer.raw
        );

        // The refusal stored nothing: the record still carries what the first create left
        // behind, at the version it was stored under.
        let read = get_config_document(&router, &id).await;
        assert_eq!(
            read.status, 200,
            "case {:?}: expected the stored configuration to still be readable, got {} with {}",
            row.case, read.status, read.raw
        );
        row.assert_matches(
            read.root(),
            "GetFieldLevelEncryptionConfig after the flipped repeat",
            &read.raw,
        );
        assert_eq!(
            read.header("etag"),
            etag,
            "case {:?}: the repeat must not move the version ({etag:?}), got {:?} in {}",
            row.case,
            read.header("etag"),
            read.raw
        );
    }
}
