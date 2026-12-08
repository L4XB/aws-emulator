// SPDX-License-Identifier: CC0-1.0

//! A field-level encryption configuration's posture towards a request naming a query-argument
//! profile it cannot resolve is the one its request SUBMITTED, and an inventory sweep over the
//! listing can tell the two postures apart — end to end over HTTP.
//!
//! RULE: `QueryArgProfileConfig$ForwardWhenQueryArgProfileIsUnknown` ("Flag to set if you want a
//! request to be forwarded to the origin even if the profile specified by the field-level
//! encryption query argument, fle-profile, is unknown",
//! `smithy_query(query="shape",shape="QueryArgProfileConfig")`) is a `@required` boolean the
//! model gives no `@default` and no service-supplied value, so it is wholly caller-supplied: the
//! boolean a request states for the section is the boolean the record carries, and every call
//! that reports the configuration reports it — the create's own 201 body,
//! `GetFieldLevelEncryption`, `GetFieldLevelEncryptionConfig`, the `FieldLevelEncryptionSummary`
//! `ListFieldLevelEncryptionConfigs` carries and the answer of an
//! `UpdateFieldLevelEncryptionConfig`. Nothing about the section's own `QueryArgProfiles`
//! normalises it, so two configurations that differ in nothing but that boolean are told apart by
//! every one of those projections.
//!
//! WHAT THIS ADDS to the flag suites beside it is the INVENTORY projection and the round trip
//! taken together: a store holding fail-open and fail-closed configurations side by side is
//! listed ONCE, and each summary has to report its own posture — the sweep that looks for
//! fail-open configurations has to be able to find exactly the ones that asked for it — and the
//! document each configuration reads back is then submitted again VERBATIM, which is what a
//! read-modify-write client does, so a posture that survives the round trip is one such a client
//! cannot be made to re-write.
//!
//! The rows differ along what the rule generalises over: both settings of the flag, crossed with
//! how many query arguments the section maps (none, one, three) — the dimension a service-side
//! normalisation of the flag would be keyed to — whether the section states its `QueryArgProfiles`
//! wrapper at all, and whether a content type section is stated beside it.
//!
//! Every assertion goes through the router, so each case exercises routing, restXml
//! (de)serialization, the handler, the persisted state and serialization — the same path a client
//! takes.
//!
//! The harness (the router, the request helpers, the configuration writer, its readers, its
//! listing, its update and the profile every mapping points at) is the configuration suites',
//! reused rather than copied.

use smithy_server_runtime::MultiServiceRouter;

use crate::distribution_lifecycle::{emulator, Answer, Node};
use crate::field_level_encryption_config_lifecycle::{
    create_config, get_config, get_config_document, Config, ContentTypeMapping, QueryArgMapping,
    Section, FORM_CONTENT_TYPE,
};
use crate::field_level_encryption_config_list::list_configs;
use crate::field_level_encryption_config_update::update_config;
use crate::field_level_encryption_profile_lifecycle::store_profile;

/// The query arguments a row maps, in the order it maps them.
const QUERY_ARGS: [&str; 3] = ["fle-profile", "alt-profile", "profile&arg"];

/// One row: how the query argument-profile section is written, and whether a content type
/// section is stated beside it.
struct Row {
    case: &'static str,
    reference: &'static str,
    /// How many query arguments the section maps, or `None` to state the section without its
    /// `QueryArgProfiles` wrapper at all.
    mapped: Option<usize>,
    /// Whether a `ContentTypeProfileConfig` is stated beside the section.
    content_type: bool,
}

/// The rows the rule is asserted over. A row that maps no query argument states a content type
/// section naming the profile, since a configuration naming a profile in neither section is
/// refused (`QueryArgProfileEmpty`, 400) and so has no stored posture to report.
const ROWS: &[Row] = &[
    Row {
        case: "one mapped query argument, no content type section",
        reference: "fle-posture-one",
        mapped: Some(1),
        content_type: false,
    },
    Row {
        case: "three mapped query arguments beside a content type section",
        reference: "fle-posture-three",
        mapped: Some(3),
        content_type: true,
    },
    Row {
        case: "a wrapper that maps nothing, beside a content type section",
        reference: "fle-posture-empty",
        mapped: Some(0),
        content_type: true,
    },
    Row {
        case: "a section stating no wrapper at all, beside a content type section",
        reference: "fle-posture-no-wrapper",
        mapped: None,
        content_type: true,
    },
];

impl Row {
    /// This row's configuration under the posture `forwards`, with every mapping naming
    /// `profile`.
    fn config(&self, forwards: bool, profile: &str) -> Config {
        let mappings = self.mapped.map(|mapped| {
            QUERY_ARGS
                .iter()
                .take(mapped)
                .map(|query_arg| QueryArgMapping::new(query_arg, profile))
                .collect()
        });
        Config::new(
            &format!("{} under a posture submitted {forwards}", self.case),
            &format!("{}-{forwards}", self.reference),
            Some("a configuration an emulator test submits"),
            Some(Section::new(forwards, mappings)),
            self.content_type.then(|| {
                Section::new(
                    false,
                    Some(vec![ContentTypeMapping::new(
                        FORM_CONTENT_TYPE,
                        Some(profile),
                    )]),
                )
            }),
        )
    }
}

/// The posture one serialised answer reports, read under the element that answer carries its
/// configuration in — a whole `FieldLevelEncryption`, a `FieldLevelEncryptionConfig` document or
/// a `FieldLevelEncryptionSummary` all carry the same section.
fn reported(node: &Node) -> Option<String> {
    node.text_at("QueryArgProfileConfig/ForwardWhenQueryArgProfileIsUnknown")
        .map(str::to_string)
}

/// The configuration section inside `answer`, wherever the answer carries it.
fn section_of<'a>(answer: &'a Answer, case: &str, context: &str) -> &'a Node {
    answer
        .root()
        .descendant("FieldLevelEncryptionConfig")
        .unwrap_or_else(|| {
            // A configuration-document read carries the configuration AS the payload root.
            if reported(answer.root()).is_some() {
                answer.root()
            } else {
                panic!("case {case:?} ({context}): expected a configuration in {}", answer.raw)
            }
        })
}

/// Assert that `answer` reports the posture `expected`.
fn assert_posture(answer: &Answer, case: &str, context: &str, expected: bool) {
    let actual = reported(section_of(answer, case, context));
    assert_eq!(
        actual.as_deref(),
        Some(expected.to_string().as_str()),
        "case {case:?} ({context}): expected ForwardWhenQueryArgProfileIsUnknown {expected}, got \
         {actual:?} in {}",
        answer.raw
    );
}

/// Create `row`'s configuration under the posture `forwards` and report its id and version.
async fn created(
    router: &MultiServiceRouter,
    config: &Config,
    forwards: bool,
) -> (String, String) {
    let answer = create_config(router, &config.xml()).await;
    assert_eq!(
        answer.status, 201,
        "case {:?}: expected HTTP 201 from CreateFieldLevelEncryptionConfig, got {} with {}",
        config.case, answer.status, answer.raw
    );
    assert_posture(&answer, &config.case, "the create's own answer", forwards);
    let id = answer.root().text_at("Id").unwrap_or_default().to_string();
    assert!(
        !id.is_empty(),
        "case {:?}: the create must mint an id, got {}",
        config.case,
        answer.raw
    );
    let etag = answer.header("etag").to_string();
    assert!(
        !etag.is_empty(),
        "case {:?}: the create must hand back a version token, got {}",
        config.case,
        answer.raw
    );
    (id, etag)
}

/// RULE: a store holding configurations of both postures reports each one's own posture — on both
/// readers of each configuration and in the ONE listing that covers them all, which is what lets
/// an inventory sweep find the fail-open configurations and only those.
#[tokio::test]
async fn every_projection_reports_the_posture_each_configuration_submitted() {
    let router = emulator();
    let profile = store_profile(&router, "fle-posture-profile").await;

    // Every row under both postures, created side by side so one listing covers both.
    let mut created_rows: Vec<(String, String, bool)> = Vec::new();
    for row in ROWS {
        for forwards in [true, false] {
            let config = row.config(forwards, &profile);
            let (id, _) = created(&router, &config, forwards).await;
            created_rows.push((config.case.clone(), id, forwards));
        }
    }

    for (case, id, forwards) in &created_rows {
        let resource = get_config(&router, id).await;
        assert_eq!(
            resource.status, 200,
            "case {case:?}: expected HTTP 200 from GetFieldLevelEncryption, got {} with {}",
            resource.status, resource.raw
        );
        assert_posture(&resource, case, "GetFieldLevelEncryption", *forwards);

        let document = get_config_document(&router, id).await;
        assert_eq!(
            document.status, 200,
            "case {case:?}: expected HTTP 200 from GetFieldLevelEncryptionConfig, got {} with {}",
            document.status, document.raw
        );
        assert_posture(&document, case, "GetFieldLevelEncryptionConfig", *forwards);
    }

    // ONE listing over the whole store: the sweep an inventory tool makes.
    let listing = list_configs(&router, "").await;
    assert_eq!(
        listing.status, 200,
        "expected HTTP 200 from ListFieldLevelEncryptionConfigs, got {} with {}",
        listing.status, listing.raw
    );
    let summaries = listing
        .root()
        .at("Items")
        .map(|items| items.children_named("FieldLevelEncryptionSummary"))
        .unwrap_or_default();
    assert_eq!(
        summaries.len(),
        created_rows.len(),
        "expected one summary per stored configuration ({}), got {} in {}",
        created_rows.len(),
        summaries.len(),
        listing.raw
    );
    for (case, id, forwards) in &created_rows {
        let summary = summaries
            .iter()
            .find(|summary| summary.text_at("Id") == Some(id.as_str()))
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected a summary for {id} in {}", listing.raw)
            });
        let actual = reported(summary);
        assert_eq!(
            actual.as_deref(),
            Some(forwards.to_string().as_str()),
            "case {case:?} (the listing's summary): expected \
             ForwardWhenQueryArgProfileIsUnknown {forwards}, got {actual:?} in {}",
            listing.raw
        );
    }

    // The sweep's own question: exactly the configurations that asked to forward report it.
    let fail_open = summaries
        .iter()
        .filter(|summary| reported(summary).as_deref() == Some("true"))
        .count();
    let asked_for_it = created_rows
        .iter()
        .filter(|(_, _, forwards)| *forwards)
        .count();
    assert_eq!(
        fail_open, asked_for_it,
        "expected the listing to report {asked_for_it} fail-open configurations, got {fail_open} \
         in {}",
        listing.raw
    );
}

/// RULE, as an invariant: the document a client reads back and submits again VERBATIM is a FIXED
/// POINT — the posture does not move — while an update that states the OTHER posture moves it,
/// and every reader follows.
#[tokio::test]
async fn a_read_modify_write_round_trip_keeps_the_posture_and_an_update_moves_it() {
    let router = emulator();
    let profile = store_profile(&router, "fle-posture-round-trip-profile").await;

    for row in ROWS {
        for forwards in [true, false] {
            let config = row.config(forwards, &profile);
            let case = config.case.as_str();
            let (id, etag) = created(&router, &config, forwards).await;

            // READ-MODIFY-WRITE: the document the reader reported, submitted again unchanged.
            let read = get_config_document(&router, &id).await;
            let replayed = update_config(&router, &id, &read.raw, Some(&etag)).await;
            assert_eq!(
                replayed.status, 200,
                "case {case:?}: expected HTTP 200 from an update that re-submits the document \
                 read back, got {} with {}",
                replayed.status, replayed.raw
            );
            assert_posture(&replayed, case, "the re-submitting update's answer", forwards);
            let version = replayed.header("etag").to_string();
            let settled = get_config_document(&router, &id).await;
            assert_posture(&settled, case, "the read after that update", forwards);

            // The OTHER posture, over the same configuration: the update answers it and every
            // reader of the record follows.
            let flipped = row.config(!forwards, &profile);
            let moved = update_config(
                &router,
                &id,
                &Config {
                    caller_reference: config.caller_reference.clone(),
                    ..flipped
                }
                .xml(),
                Some(&version),
            )
            .await;
            assert_eq!(
                moved.status, 200,
                "case {case:?}: expected HTTP 200 from the update that states the other posture, \
                 got {} with {}",
                moved.status, moved.raw
            );
            assert_posture(&moved, case, "the flipping update's answer", !forwards);
            let resource = get_config(&router, &id).await;
            assert_posture(
                &resource,
                case,
                "GetFieldLevelEncryption after the flip",
                !forwards,
            );
            let document = get_config_document(&router, &id).await;
            assert_posture(
                &document,
                case,
                "GetFieldLevelEncryptionConfig after the flip",
                !forwards,
            );
        }
    }
}
