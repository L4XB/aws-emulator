// SPDX-License-Identifier: CC0-1.0

//! Which posture a stored field-level encryption configuration takes towards a request
//! CloudFront has NO profile to encrypt the fields of — end to end over HTTP.
//!
//! Every assertion goes through the router, so each case exercises routing, restXml
//! (de)serialization, the handler, the persisted state and serialization — the same path a
//! client takes.
//!
//! RULE: a configuration carries ONE such posture, not two.
//! `QueryArgProfileConfig$ForwardWhenQueryArgProfileIsUnknown` ("Flag to set if you want a
//! request to be forwarded to the origin even if the profile specified by the field-level
//! encryption query argument, fle-profile, is unknown") and
//! `ContentTypeProfileConfig$ForwardWhenContentTypeIsUnknown` ("If true, content is forwarded
//! without being encrypted when the content type is unknown. If false (the default), an error is
//! returned when the content type is unknown") word the same decision for the two things that
//! can fail to resolve
//! (`smithy_query(query="shape",shape="QueryArgProfileConfig,ContentTypeProfileConfig")`), and
//! the configuration is STORED under the posture its content type section states: a
//! configuration that states no content type section at all is stored not forwarding, the
//! setting the model calls that flag's default. The stored posture is what the call that wrote
//! the record answers and what every reader of the record reports, whatever the query argument
//! section's own flag submitted and whatever either section maps.
//!
//! The rows span what the rule generalises over: the content type section absent, stated
//! forwarding and stated not forwarding, crossed with both settings of the query argument
//! section's own flag, with how many query arguments that section maps (none through three) and
//! whether it states its `QueryArgProfiles` wrapper at all, and with content type sections that
//! map nothing and ones that map a profile. Each row is asserted on the create's own 201 body,
//! on `GetFieldLevelEncryption`, on `GetFieldLevelEncryptionConfig` and on the summary
//! `ListFieldLevelEncryptionConfigs` carries, beside the mapping and the sibling flag the record
//! holds — so an answer reporting a plausible posture over a mapping it lost fails here too.
//!
//! The second test closes the rule as a change: an update whose content type section states the
//! OTHER posture moves the stored posture, and every reader follows.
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

/// How a row states its query argument-profile mapping wrapper.
#[derive(Clone, Copy, Debug)]
enum Wrapper {
    /// The section is stated WITHOUT its `QueryArgProfiles` wrapper.
    LeftOut,
    /// The wrapper is stated, mapping this many query arguments to the stored profile.
    Mapping(usize),
}

/// One row: how the query argument section is written, the content type section stated beside it
/// — where the configuration states its posture — and the posture the record then holds.
#[derive(Clone, Copy, Debug)]
struct Row {
    case: &'static str,
    reference: &'static str,
    /// `ForwardWhenQueryArgProfileIsUnknown` the query argument section submits.
    submitted: bool,
    wrapper: Wrapper,
    /// `ForwardWhenContentTypeIsUnknown` of the content type section, with how many content
    /// types it maps to the stored profile, or `None` to state no content type section at all.
    content_type: Option<(bool, usize)>,
    /// The posture the stored record has to report, written out row by row rather than derived
    /// from the request, so a changed rule fails this suite.
    posture: bool,
}

/// The rows. Every row names the stored profile in one of its two sections, since a
/// configuration naming one in neither is refused (`QueryArgProfileEmpty`, 400) and so has no
/// stored posture to report.
const ROWS: &[Row] = &[
    Row {
        case: "the flag submitted off over one mapped query argument, beside a forwarding \
               content type section that maps nothing",
        reference: "fle-posture-off-forwarding-empty",
        submitted: false,
        wrapper: Wrapper::Mapping(1),
        content_type: Some((true, 0)),
        posture: true,
    },
    Row {
        case: "the flag submitted on over one mapped query argument, with no content type \
               section at all",
        reference: "fle-posture-on-no-section",
        submitted: true,
        wrapper: Wrapper::Mapping(1),
        content_type: None,
        posture: false,
    },
    Row {
        case: "the flag submitted off over one mapped query argument, with no content type \
               section at all",
        reference: "fle-posture-off-no-section",
        submitted: false,
        wrapper: Wrapper::Mapping(1),
        content_type: None,
        posture: false,
    },
    Row {
        case: "the flag submitted on over one mapped query argument, beside a forwarding \
               content type section that maps nothing",
        reference: "fle-posture-on-forwarding-empty",
        submitted: true,
        wrapper: Wrapper::Mapping(1),
        content_type: Some((true, 0)),
        posture: true,
    },
    Row {
        case: "the flag submitted off over three mapped query arguments, beside a content type \
               section that does not forward and maps the profile",
        reference: "fle-posture-off-strict-mapped",
        submitted: false,
        wrapper: Wrapper::Mapping(3),
        content_type: Some((false, 1)),
        posture: false,
    },
    Row {
        case: "the flag submitted on over a wrapper that maps nothing, beside a forwarding \
               content type section that maps the profile",
        reference: "fle-posture-on-empty-wrapper",
        submitted: true,
        wrapper: Wrapper::Mapping(0),
        content_type: Some((true, 1)),
        posture: true,
    },
    Row {
        case: "the flag submitted off over a section stating no wrapper at all, beside a \
               forwarding content type section that maps the profile",
        reference: "fle-posture-off-no-wrapper",
        submitted: false,
        wrapper: Wrapper::LeftOut,
        content_type: Some((true, 1)),
        posture: true,
    },
    Row {
        case: "the flag submitted on over two mapped query arguments, beside a content type \
               section that does not forward and maps nothing",
        reference: "fle-posture-on-strict-empty",
        submitted: true,
        wrapper: Wrapper::Mapping(2),
        content_type: Some((false, 0)),
        posture: false,
    },
];

impl Row {
    /// How many query arguments this row's section maps.
    fn mapped(&self) -> usize {
        match self.wrapper {
            Wrapper::LeftOut => 0,
            Wrapper::Mapping(count) => count,
        }
    }

    /// This row's configuration, with the content type section `content_type` states, every
    /// mapping naming `profile`.
    fn config(&self, content_type: Option<(bool, usize)>, profile: &str) -> Config {
        let mappings = match self.wrapper {
            Wrapper::LeftOut => None,
            Wrapper::Mapping(count) => Some(
                QUERY_ARGS
                    .iter()
                    .take(count)
                    .map(|query_arg| QueryArgMapping::new(query_arg, profile))
                    .collect(),
            ),
        };
        Config::new(
            self.case,
            self.reference,
            Some("a configuration an emulator test submits"),
            Some(Section::new(self.submitted, mappings)),
            content_type.map(|(forwards, mapped)| {
                Section::new(
                    forwards,
                    Some(
                        (0..mapped)
                            .map(|_| ContentTypeMapping::new(FORM_CONTENT_TYPE, Some(profile)))
                            .collect(),
                    ),
                )
            }),
        )
    }
}

/// The `FieldLevelEncryptionConfig` one answer carries, wherever it carries it: the
/// configuration reader serves it as the payload, and the create, the update and the resource
/// read nest it under `FieldLevelEncryption`.
fn configuration<'a>(answer: &'a Answer, case: &str, context: &str) -> &'a Node {
    answer
        .root()
        .descendant("FieldLevelEncryptionConfig")
        .unwrap_or_else(|| {
            panic!(
                "case {case:?} ({context}): expected a FieldLevelEncryptionConfig in {}",
                answer.raw
            )
        })
}

/// The `FieldLevelEncryptionSummary` a listing carries for the configuration `id`.
fn summary_of<'a>(page: &'a Answer, id: &str, case: &str) -> &'a Node {
    page.root()
        .at("Items")
        .map(|items| items.children_named("FieldLevelEncryptionSummary"))
        .unwrap_or_default()
        .into_iter()
        .find(|summary| summary.text_at("Id") == Some(id))
        .unwrap_or_else(|| panic!("case {case:?}: no summary for {id} in {}", page.raw))
}

/// Assert that `node` reports the posture `expected`, beside the mapping the request submitted
/// and the content type flag `content_type` states.
fn assert_posture(
    node: &Node,
    row: &Row,
    context: &str,
    expected: bool,
    content_type: Option<(bool, usize)>,
    raw: &str,
) {
    let case = row.case;
    let flag = node.text_at("QueryArgProfileConfig/ForwardWhenQueryArgProfileIsUnknown");
    assert_eq!(
        flag,
        Some(expected.to_string().as_str()),
        "case {case:?} ({context}): expected ForwardWhenQueryArgProfileIsUnknown {expected}, got \
         {flag:?} in {raw}"
    );

    // The posture travels beside the mapping it is reported with, so both come out of the one
    // document: an answer carrying the right posture over a mapping it dropped fails here.
    let mapped = row.mapped();
    match row.wrapper {
        Wrapper::LeftOut => assert!(
            node.at("QueryArgProfileConfig/QueryArgProfiles").is_none(),
            "case {case:?} ({context}): expected no QueryArgProfiles wrapper, got {raw}"
        ),
        Wrapper::Mapping(_) => {
            let quantity = node.text_at("QueryArgProfileConfig/QueryArgProfiles/Quantity");
            assert_eq!(
                quantity,
                Some(mapped.to_string().as_str()),
                "case {case:?} ({context}): expected QueryArgProfiles Quantity {mapped}, got \
                 {quantity:?} in {raw}"
            );
        }
    }
    let listed = node
        .at("QueryArgProfileConfig/QueryArgProfiles/Items")
        .map(|items| items.children_named("QueryArgProfile"))
        .unwrap_or_default();
    assert_eq!(
        listed.len(),
        mapped,
        "case {case:?} ({context}): expected {mapped} QueryArgProfile entries, got {} in {raw}",
        listed.len()
    );

    // The content type section's own flag is reported as SUBMITTED, which is what the posture is
    // read from; a configuration that states no such section is reported with the one the
    // service supplies, whose flag is the documented default.
    let sibling = node.text_at("ContentTypeProfileConfig/ForwardWhenContentTypeIsUnknown");
    let expected_sibling = content_type.is_some_and(|(forwards, _)| forwards);
    assert_eq!(
        sibling,
        Some(expected_sibling.to_string().as_str()),
        "case {case:?} ({context}): expected ForwardWhenContentTypeIsUnknown {expected_sibling}, \
         got {sibling:?} in {raw}"
    );
}

/// Create `document` and report its id and version, asserting the create answers the posture
/// `expected`.
async fn created(
    router: &MultiServiceRouter,
    row: &Row,
    document: &Config,
    expected: bool,
    content_type: Option<(bool, usize)>,
) -> (String, String) {
    let answer = create_config(router, &document.xml()).await;
    assert_eq!(
        answer.status, 201,
        "case {:?}: expected HTTP 201 from CreateFieldLevelEncryptionConfig, got {} with {}",
        row.case, answer.status, answer.raw
    );
    assert_posture(
        configuration(&answer, row.case, "the create's answer"),
        row,
        "the create's answer",
        expected,
        content_type,
        &answer.raw,
    );
    let id = answer.root().text_at("Id").unwrap_or_default().to_string();
    assert!(
        !id.is_empty(),
        "case {:?}: the create must mint an id, got {}",
        row.case,
        answer.raw
    );
    let etag = answer.header("etag").to_string();
    assert!(
        !etag.is_empty(),
        "case {:?}: the create must hand back a version token, got {}",
        row.case,
        answer.raw
    );
    (id, etag)
}

/// RULE: the configuration is stored under the posture its content type section states, and the
/// create, both readers and the listing's summary all report that stored posture.
#[tokio::test]
async fn every_projection_reports_the_one_posture_the_configuration_states() {
    let router: MultiServiceRouter = emulator();
    let profile = store_profile(&router, "fle-one-posture-profile").await;

    for row in ROWS {
        let document = row.config(row.content_type, &profile);
        let (id, etag) = created(&router, row, &document, row.posture, row.content_type).await;

        let resource = get_config(&router, &id).await;
        assert_eq!(
            resource.status, 200,
            "case {:?}: expected HTTP 200 from GetFieldLevelEncryption, got {} with {}",
            row.case, resource.status, resource.raw
        );
        assert_posture(
            configuration(&resource, row.case, "GetFieldLevelEncryption"),
            row,
            "GetFieldLevelEncryption",
            row.posture,
            row.content_type,
            &resource.raw,
        );

        let read = get_config_document(&router, &id).await;
        assert_eq!(
            read.status, 200,
            "case {:?}: expected HTTP 200 from GetFieldLevelEncryptionConfig, got {} with {}",
            row.case, read.status, read.raw
        );
        assert_posture(
            read.root(),
            row,
            "GetFieldLevelEncryptionConfig",
            row.posture,
            row.content_type,
            &read.raw,
        );
        assert_eq!(
            read.header("etag"),
            etag,
            "case {:?}: the configuration read answers at the version the create minted \
             ({etag:?}), got {}",
            row.case,
            read.raw
        );

        let page = list_configs(&router, "").await;
        assert_posture(
            summary_of(&page, &id, row.case),
            row,
            "the ListFieldLevelEncryptionConfigs summary",
            row.posture,
            row.content_type,
            &page.raw,
        );
    }
}

/// RULE, as a change: an update whose content type section states the OTHER posture moves the
/// stored posture, and every reader of the record follows.
#[tokio::test]
async fn an_update_that_states_the_other_posture_moves_the_stored_one() {
    let router: MultiServiceRouter = emulator();
    let profile = store_profile(&router, "fle-one-posture-update-profile").await;

    for row in ROWS {
        let document = row.config(row.content_type, &profile);
        let (id, etag) = created(&router, row, &document, row.posture, row.content_type).await;

        // The other posture over the same mappings: a row that states no content type section
        // states one covering the one content type field-level encryption reads fields out of.
        let moved_content_type = Some((
            !row.posture,
            row.content_type.map_or(1, |(_, mapped)| mapped.max(1)),
        ));
        let moved = row.config(moved_content_type, &profile);
        let updated = update_config(&router, &id, &moved.xml(), Some(&etag)).await;
        assert_eq!(
            updated.status, 200,
            "case {:?}: expected HTTP 200 from UpdateFieldLevelEncryptionConfig, got {} with {}",
            row.case, updated.status, updated.raw
        );
        assert_posture(
            configuration(&updated, row.case, "the update's answer"),
            row,
            "the update's answer",
            !row.posture,
            moved_content_type,
            &updated.raw,
        );

        let read = get_config_document(&router, &id).await;
        assert_posture(
            read.root(),
            row,
            "GetFieldLevelEncryptionConfig after the update",
            !row.posture,
            moved_content_type,
            &read.raw,
        );
    }
}
