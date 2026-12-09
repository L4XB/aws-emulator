// SPDX-License-Identifier: CC0-1.0

//! An INDEPENDENT read of a field-level encryption configuration reports the query
//! argument-profile forwarding posture the create was given — end to end over HTTP.
//!
//! Every assertion goes through the router, so each case exercises routing, restXml
//! (de)serialization, the handler, the persisted state and serialization — the same path a
//! client takes.
//!
//! RULE: `QueryArgProfileConfig$ForwardWhenQueryArgProfileIsUnknown` is a `@required` boolean
//! the model gives no `@default` (`smithy_query(query="shape",shape="QueryArgProfileConfig")`),
//! and it states the configuration's ONE posture towards a request CloudFront cannot resolve a
//! profile for: the configuration is stored under the posture its `ContentTypeProfileConfig`
//! states — not forwarding for one that states no content type section, the setting the model
//! calls that flag's default — and `GetFieldLevelEncryptionConfig` reports the stored boolean
//! unchanged at the version the create handed back, whatever the query argument section
//! submitted and whatever else the configuration carries.
//!
//! WHAT the rows span is what the rule generalises over and what it must IGNORE: both settings
//! of the submitted flag, crossed with how many query arguments the stated section maps (none,
//! one, two, three) and whether it states its `QueryArgProfiles` wrapper at all, and crossed
//! again with the sibling `ContentTypeProfileConfig` (left out, stated under either setting of
//! its own flag) — which is what decides the posture. The create's echo, the resource read and
//! the configuration read are asserted on each row, so a projection that agrees with the record
//! on one path and not the other fails here.
//!
//! The negative controls keep the same reader honest: an id no configuration is held under is
//! `NoSuchFieldLevelEncryptionConfig` (404) carrying the sentence CloudFront sends for it, and a
//! create whose query argument mapping names a profile this account does not hold is
//! `NoSuchFieldLevelEncryptionProfile` (404) and stores nothing.
//!
//! The harness (the router, the request helpers, the configuration document, its readers and
//! the profile every mapping points at) is the configuration suites', reused rather than copied.

use smithy_server_runtime::MultiServiceRouter;

use crate::distribution_lifecycle::{emulator, Answer, Node};
use crate::field_level_encryption_config_lifecycle::{
    create_config, get_config, get_config_document, Config, ContentTypeMapping, QueryArgMapping,
    Section, FORM_CONTENT_TYPE,
};
use crate::field_level_encryption_profile_lifecycle::store_profile;

/// The sentences these refusals carry on the wire, spelled out here rather than taken from the
/// crate, so a reworded refusal fails this suite.
const NO_SUCH_CONFIG_MESSAGE: &str = "The specified field level encryption config does not exist.";
const NO_SUCH_PROFILE_MESSAGE: &str = "The specified field level encryption profile does not exist.";

/// A configuration id written the way this service mints one (`C` and 13 characters of the id
/// alphabet) that no create of this suite stores, so it addresses no configuration.
const ABSENT_CONFIG_ID: &str = "CZZZZZZZZZZZZZ";

/// A profile id written the way this service mints one that no create of this suite stores.
const ABSENT_PROFILE_ID: &str = "PZZZZZZZZZZZZZ";

/// The query argument names a row maps, in the order it maps them.
const QUERY_ARGS: [&str; 3] = ["fle-profile", "alt-profile", "profile&arg"];

/// How a row states its `QueryArgProfiles` wrapper.
#[derive(Clone, Copy, Debug)]
enum Wrapper {
    /// The whole wrapper is left out of the stated section.
    LeftOut,
    /// The wrapper is stated, mapping this many query arguments to the stored profile.
    Mapping(usize),
}

impl Wrapper {
    /// How many query arguments this wrapper maps.
    fn mapped(self) -> usize {
        match self {
            Self::LeftOut => 0,
            Self::Mapping(count) => count,
        }
    }
}

/// One row: the flag the query argument section states, the wrapper it states it over, and
/// `ForwardWhenContentTypeIsUnknown` of a content type section stated beside it (`None` leaves
/// that section out of the document).
#[derive(Clone, Copy, Debug)]
struct Row {
    case: &'static str,
    submitted: bool,
    wrapper: Wrapper,
    content_type: Option<bool>,
}

/// The rows. A row whose query argument section maps nothing names the profile in a content type
/// mapping instead, since a configuration naming a profile in neither section is refused
/// (`QueryArgProfileEmpty`, 400).
const ROWS: &[Row] = &[
    Row {
        case: "the flag OFF over one mapped query argument, no content type section",
        submitted: false,
        wrapper: Wrapper::Mapping(1),
        content_type: None,
    },
    Row {
        case: "the flag ON over one mapped query argument, no content type section",
        submitted: true,
        wrapper: Wrapper::Mapping(1),
        content_type: None,
    },
    Row {
        case: "the flag OFF over two mapped query arguments, beside a fail-open content type \
               section",
        submitted: false,
        wrapper: Wrapper::Mapping(2),
        content_type: Some(true),
    },
    Row {
        case: "the flag OFF over three mapped query arguments, beside a fail-closed content \
               type section",
        submitted: false,
        wrapper: Wrapper::Mapping(3),
        content_type: Some(false),
    },
    Row {
        case: "the flag ON over three mapped query arguments, beside a fail-closed content type \
               section",
        submitted: true,
        wrapper: Wrapper::Mapping(3),
        content_type: Some(false),
    },
    Row {
        case: "the flag OFF over a wrapper that maps nothing",
        submitted: false,
        wrapper: Wrapper::Mapping(0),
        content_type: Some(true),
    },
    Row {
        case: "the flag ON over a wrapper that maps nothing",
        submitted: true,
        wrapper: Wrapper::Mapping(0),
        content_type: Some(false),
    },
    Row {
        case: "the flag OFF over a section stating no wrapper at all",
        submitted: false,
        wrapper: Wrapper::LeftOut,
        content_type: Some(false),
    },
    Row {
        case: "the flag ON over a section stating no wrapper at all",
        submitted: true,
        wrapper: Wrapper::LeftOut,
        content_type: Some(true),
    },
];

/// The configuration `row` submits under the caller reference `reference`, every mapping naming
/// the stored profile `profile`.
fn config(row: &Row, reference: &str, profile: &str) -> Config {
    let mappings: Option<Vec<QueryArgMapping>> = match row.wrapper {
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
        row.case,
        reference,
        Some("a configuration an emulator test submits"),
        Some(Section::new(row.submitted, mappings)),
        row.content_type.map(|forwarding| {
            Section::new(
                forwarding,
                Some(vec![ContentTypeMapping::new(
                    FORM_CONTENT_TYPE,
                    Some(profile),
                )]),
            )
        }),
    )
}

/// The `FieldLevelEncryptionConfig` one answer carries: the configuration reader serves it as
/// the payload, and the create and the resource read nest it under `FieldLevelEncryption`.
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

/// Assert that `node` reports the posture `row`'s configuration is stored under, beside the
/// mapping it submitted and the sibling section's own flag.
///
/// The posture is asserted BESIDE the mapping, because the flag alone does not separate a
/// section this service READ from one it lost: a lost section is supplied as a mapping that maps
/// nothing, so an answer reporting a plausible flag over a mapping it dropped fails here.
fn assert_posture(node: &Node, row: &Row, context: &str, raw: &str) {
    let case = row.case;
    // The configuration's one posture: the content type section's own setting, and not
    // forwarding where the request states no content type section at all.
    let expected = row.content_type.unwrap_or(false);
    let flag = node.text_at("QueryArgProfileConfig/ForwardWhenQueryArgProfileIsUnknown");
    assert_eq!(
        flag,
        Some(expected.to_string().as_str()),
        "case {case:?} ({context}): expected ForwardWhenQueryArgProfileIsUnknown {expected}, got \
         {flag:?} in {raw}"
    );

    let mapped = row.wrapper.mapped();
    match row.wrapper {
        // A section the request states WITHOUT its wrapper is stored without one.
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
    for (index, mapping) in listed.iter().enumerate() {
        let query_arg = mapping.text_at("QueryArg");
        assert_eq!(
            query_arg,
            Some(QUERY_ARGS[index]),
            "case {case:?} ({context}): expected mapping {index} to carry QueryArg {:?}, got \
             {query_arg:?} in {raw}",
            QUERY_ARGS[index]
        );
    }

    // The sibling section's own flag is reported as submitted, which is what the posture above
    // is read from: "If false (the default), an error is returned when the content type is
    // unknown"
    // (`smithy_query(query="doc",shape="ContentTypeProfileConfig",member="ForwardWhenContentTypeIsUnknown")`),
    // and that documented default is what the section the service supplies carries.
    let sibling = node.text_at("ContentTypeProfileConfig/ForwardWhenContentTypeIsUnknown");
    let expected_sibling = row.content_type.unwrap_or(false);
    assert_eq!(
        sibling,
        Some(expected_sibling.to_string().as_str()),
        "case {case:?} ({context}): expected ForwardWhenContentTypeIsUnknown {expected_sibling}, \
         got {sibling:?} in {raw}"
    );
}

/// RULE: the configuration read reports the posture the create was given, at the version
/// the create handed back — and the create's own echo and the resource read report the same one.
#[tokio::test]
async fn the_configuration_read_reports_the_posture_the_create_was_given() {
    let router: MultiServiceRouter = emulator();
    let profile = store_profile(&router, "fle-created-flag-profile").await;

    for (index, row) in ROWS.iter().enumerate() {
        let document = config(row, &format!("fle-created-flag-{index}"), &profile);
        let created = create_config(&router, &document.xml()).await;
        assert_eq!(
            created.status, 201,
            "case {:?}: expected HTTP 201 from CreateFieldLevelEncryptionConfig, got {} with {}",
            row.case, created.status, created.raw
        );
        assert_posture(
            configuration(&created, row.case, "CreateFieldLevelEncryptionConfig"),
            row,
            "CreateFieldLevelEncryptionConfig",
            &created.raw,
        );
        let id = created.root().text_at("Id").unwrap_or_default().to_string();
        assert!(
            !id.is_empty(),
            "case {:?}: the create must mint an id, got {}",
            row.case,
            created.raw
        );
        let etag = created.header("etag").to_string();
        assert!(
            !etag.is_empty(),
            "case {:?}: the create must hand back a version token, got {}",
            row.case,
            created.raw
        );

        // The INDEPENDENT read, which is where the posture a client verifies comes from.
        let document_read = get_config_document(&router, &id).await;
        assert_eq!(
            document_read.status, 200,
            "case {:?}: expected HTTP 200 from GetFieldLevelEncryptionConfig, got {} with {}",
            row.case, document_read.status, document_read.raw
        );
        assert_posture(
            document_read.root(),
            row,
            "GetFieldLevelEncryptionConfig",
            &document_read.raw,
        );
        assert_eq!(
            document_read.header("etag"),
            etag,
            "case {:?}: the configuration read answers at the version the create handed back \
             ({etag:?}), got {}",
            row.case,
            document_read.raw
        );
        let comment = document_read.root().text_at("Comment").map(str::to_string);
        let submitted_comment = document.effective_comment();
        assert_eq!(
            comment.as_deref(),
            Some(submitted_comment.as_str()),
            "case {:?}: expected Comment {submitted_comment:?}, got {comment:?} in {}",
            row.case,
            document_read.raw
        );

        // The resource read answers from the same record, so it cannot disagree with it.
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
            &resource.raw,
        );

        // Reading changes nothing: the same read again answers the same posture at the same
        // version.
        let again = get_config_document(&router, &id).await;
        assert_posture(
            again.root(),
            row,
            "a repeated GetFieldLevelEncryptionConfig",
            &again.raw,
        );
        assert_eq!(
            again.header("etag"),
            etag,
            "case {:?}: a repeated read answers at the same version, got {}",
            row.case,
            again.raw
        );
    }
}

/// The same reader's negative controls: an id no configuration is held under is refused 404
/// `NoSuchFieldLevelEncryptionConfig`, and a create whose query argument mapping names a profile
/// this account does not hold is refused 404 `NoSuchFieldLevelEncryptionProfile` and stores
/// nothing.
#[tokio::test]
async fn the_reader_refuses_an_id_no_configuration_is_held_under() {
    let router: MultiServiceRouter = emulator();
    let profile = store_profile(&router, "fle-created-flag-refusal-profile").await;

    let absent = get_config_document(&router, ABSENT_CONFIG_ID).await;
    assert_eq!(
        absent.status, 404,
        "an id no configuration is held under must be 404, got {} with {}",
        absent.status, absent.raw
    );
    assert_eq!(
        absent.error_code(),
        "NoSuchFieldLevelEncryptionConfig",
        "expected NoSuchFieldLevelEncryptionConfig, got {}",
        absent.raw
    );
    let message = absent.root().find_text("Message").unwrap_or_default();
    assert_eq!(
        message, NO_SUCH_CONFIG_MESSAGE,
        "expected the absent-record sentence {NO_SUCH_CONFIG_MESSAGE:?}, got {message:?}"
    );

    let reference = "fle-created-flag-absent-profile";
    let unknown_profile = Config::new(
        "a query argument mapping naming a profile this account does not hold",
        reference,
        Some("the profile is not there"),
        Some(Section::new(
            false,
            Some(vec![QueryArgMapping::new("fle-profile", ABSENT_PROFILE_ID)])),
        ),
        None,
    );
    let refused = create_config(&router, &unknown_profile.xml()).await;
    assert_eq!(
        refused.status, 404,
        "a mapping naming no stored profile must be 404, got {} with {}",
        refused.status, refused.raw
    );
    assert_eq!(
        refused.error_code(),
        "NoSuchFieldLevelEncryptionProfile",
        "expected NoSuchFieldLevelEncryptionProfile, got {}",
        refused.raw
    );
    let message = refused.root().find_text("Message").unwrap_or_default();
    assert_eq!(
        message, NO_SUCH_PROFILE_MESSAGE,
        "expected the absent-profile sentence {NO_SUCH_PROFILE_MESSAGE:?}, got {message:?}"
    );

    // The refusal stored nothing, so the same reference now creates a configuration naming the
    // stored profile — and its posture reads back as the one that configuration carries.
    let row = Row {
        case: "the same reference, naming the stored profile, the flag OFF",
        submitted: false,
        wrapper: Wrapper::Mapping(1),
        content_type: None,
    };
    let allowed = config(&row, reference, &profile);
    let created = create_config(&router, &allowed.xml()).await;
    assert_eq!(
        created.status, 201,
        "case {:?}: expected HTTP 201 from the create, got {} with {}",
        row.case, created.status, created.raw
    );
    let id = created.root().text_at("Id").unwrap_or_default().to_string();
    let read = get_config_document(&router, &id).await;
    assert_eq!(
        read.status, 200,
        "case {:?}: expected HTTP 200 from GetFieldLevelEncryptionConfig, got {} with {}",
        row.case, read.status, read.raw
    );
    assert_posture(
        read.root(),
        &row,
        "GetFieldLevelEncryptionConfig after the refused create",
        &read.raw,
    );
}
