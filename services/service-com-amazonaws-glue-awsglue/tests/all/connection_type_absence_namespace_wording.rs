// SPDX-License-Identifier: CC0-1.0

//! The WORDING each of this service's two connection-type namespaces states an absence in,
//! read through `DescribeConnectionType` and through `DeleteConnectionType` side by side.
//!
//! RULE: an operation that addresses a connection type by name alone resolves that name in the
//! namespace it belongs to and states an absence in the wording of the namespace and the
//! operation that resolved it — a read of a name in the ACCOUNT's own `REST-` prefixed registry
//! that holds no registration under it is refused as a connection type that does not exist, a
//! read of any other name, resolved against the connectors the SERVICE publishes, as a
//! connection type that is not available, and a delete, which only ever addresses the
//! account's registry, names the type the request asked for in its own sentence.
//!
//! What this suite adds to the three suites that already table the read's refusal
//! (`crate::connection_type_namespace_absence`, `crate::connection_type_absent_refusal`,
//! `crate::connection_type_description`) is that the three wordings of one surface stay
//! DISTINGUISHABLE: the read's two sentences are not each other's, and neither is the delete's
//! template, so a client can tell which namespace it addressed and which operation refused it
//! from the sentence alone.
//!
//! `DescribeConnectionType` models `InvalidInputException` and `DeleteConnectionType` models
//! `EntityNotFoundException`, both at HTTP 400, and `ConnectionType` is `@required` targeting
//! `NameString` (length 1..255) on each — from
//! `smithy_query(query="operation", operation="DescribeConnectionType,DeleteConnectionType")`.
//! The model documents no message text for any of them, so each sentence is recorded
//! behaviour.
//!
//! The rows differ along what the rule generalises over: which namespace the name is in, how
//! the name is spelled (case, length, separators, a suffix against a registered one), whether
//! a registration under it never existed or was deleted, and whether the name is one of the
//! connectors the service itself ships.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator, error_code, error_message, ok};

/// The prefix a name of the account's own registry carries
/// (`RegisterConnectionTypeRequest$ConnectionType`: "must be prefixed with "REST-" to indicate
/// it is a REST-based connector").
const PREFIX: &str = "REST-";

/// The sentence a read of a name in the account's registry that holds no registration under it
/// is refused with.
const DOES_NOT_EXIST: &str = "The connection type does not exist.";

/// The sentence a read of a name outside that registry that names no connector the service
/// ships is refused with.
const NOT_AVAILABLE: &str = "The connection type is not available.";

/// Names of connectors the SERVICE publishes, from this crate's shipped catalog
/// (`src/state/connection_type_catalog/entries.rs`, the entries `ListConnectionTypes` serves):
/// each is described for every caller and none is a registration of this account, so none can
/// be deleted. `ADOBEANALYTICS` and `BLACKBAUD` are entries no other suite in this crate
/// reads.
const SHIPPED: [&str; 3] = ["ADOBEANALYTICS", "BLACKBAUD", "SALESFORCE"];

/// The delete's own sentence for a name this account registered nothing under: fixed text
/// around the name the request addressed, and no trailing period.
fn delete_refusal(connection_type: &str) -> String {
    format!("Connection type {connection_type} does not exist")
}

/// The whole `RegisterConnectionType` request for one name — only the name varies, so what a
/// row asserts is about the name alone.
fn registration(connection_type: &str) -> Value {
    json!({
        "ConnectionType": connection_type,
        "IntegrationType": "REST",
        "ConnectionProperties": {
            "Url": {
                "Name": "Instance URL",
                "Required": true,
                "PropertyType": "USER_INPUT",
                "DefaultValue": "https://api.example.test",
            },
        },
        "ConnectorAuthenticationConfiguration": {
            "AuthenticationTypes": ["BASIC"],
            "BasicAuthenticationProperties": {
                "Username": { "Name": "Username", "Required": true, "PropertyType": "USER_INPUT" },
                "Password": { "Name": "Password", "Required": true, "PropertyType": "SECRET" },
            },
        },
        "RestConfiguration": {
            "GlobalSourceConfiguration": {
                "RequestMethod": "GET",
                "RequestPath": "/v1",
                "ResponseConfiguration": { "ResultPath": "$.records" },
            },
        },
    })
}

/// Read one connection type's options.
async fn describe(router: &MultiServiceRouter, connection_type: &str) -> (u16, Value) {
    call(
        router,
        "DescribeConnectionType",
        &json!({ "ConnectionType": connection_type }),
    )
    .await
}

/// Delete one connection type.
async fn delete(router: &MultiServiceRouter, connection_type: &str) -> (u16, Value) {
    call(
        router,
        "DeleteConnectionType",
        &json!({ "ConnectionType": connection_type }),
    )
    .await
}

/// A read of a name no connection type is held under is refused in the wording of the
/// namespace that name belongs to: the account's own registry words it as a type that does not
/// exist, and the connectors the service publishes word it as a type that is not available.
#[tokio::test]
async fn a_read_words_an_absence_for_the_namespace_the_name_is_in() {
    let router = emulator();

    // One registration held throughout and one held and deleted, so every refusal below is
    // about its own name and not about an empty registry.
    let held = format!("{PREFIX}HELD");
    let removed = format!("{PREFIX}REMOVED");
    ok(&router, "RegisterConnectionType", &registration(&held)).await;
    ok(&router, "RegisterConnectionType", &registration(&removed)).await;
    ok(
        &router,
        "DeleteConnectionType",
        &json!({ "ConnectionType": &removed }),
    )
    .await;

    // (case, the name read, the sentence its namespace words an absence in)
    let rows: Vec<(&str, String, &str)> = vec![
        (
            "a registry name nothing ever registered",
            format!("{PREFIX}NEVER-REGISTERED"),
            DOES_NOT_EXIST,
        ),
        (
            "a registry name a delete removed",
            removed.clone(),
            DOES_NOT_EXIST,
        ),
        (
            "a registry name differing from a held one only in its suffix",
            format!("{held}-2"),
            DOES_NOT_EXIST,
        ),
        (
            "a registry name differing from a held one only in case",
            held.to_lowercase().replace("rest-", PREFIX),
            DOES_NOT_EXIST,
        ),
        (
            "a registry name of one character past the prefix",
            format!("{PREFIX}Q"),
            DOES_NOT_EXIST,
        ),
        (
            // `NameString` is length 1..255, so a name at the ceiling sits on the published
            // upper bound of the member.
            "a registry name at the 255 ceiling",
            format!("{PREFIX}{}", "N".repeat(255 - PREFIX.len())),
            DOES_NOT_EXIST,
        ),
        (
            "a token outside the registry nobody publishes",
            "SIM-NO-SUCH-CONNECTION-TYPE".to_string(),
            NOT_AVAILABLE,
        ),
        (
            "a lowercase token outside the registry",
            "no-such-connection-type".to_string(),
            NOT_AVAILABLE,
        ),
        (
            "the registry prefix spelled in lowercase, which is outside the registry",
            "rest-held".to_string(),
            NOT_AVAILABLE,
        ),
        (
            "a shipped connector in lowercase",
            SHIPPED[0].to_lowercase(),
            NOT_AVAILABLE,
        ),
        (
            "a shipped connector with a trailing space",
            format!("{} ", SHIPPED[1]),
            NOT_AVAILABLE,
        ),
        (
            "a name of one character",
            "Q".to_string(),
            NOT_AVAILABLE,
        ),
        (
            "a name at the 255 ceiling outside the registry",
            "N".repeat(255),
            NOT_AVAILABLE,
        ),
    ];

    for (case, name, expected) in &rows {
        let (status, body) = describe(&router, name).await;
        assert_eq!(
            status, 400,
            "case {case:?} ({name:?}): expected 400, got {status} with {body}"
        );
        assert!(
            error_code(&body).ends_with("InvalidInputException"),
            "case {case:?} ({name:?}): expected InvalidInputException, got {:?} in {body}",
            error_code(&body)
        );
        assert_eq!(
            error_message(&body),
            *expected,
            "case {case:?} ({name:?}): expected Message {expected:?}, got {:?}",
            error_message(&body)
        );
        assert!(
            !error_message(&body).contains(name.as_str()),
            "case {case:?} ({name:?}): the refusal names nothing of the request, got {:?}",
            error_message(&body)
        );
    }

    // The registration still held and every connector the service publishes are answered, so
    // the refusals above are about the names asked for and the reads recorded nothing.
    let read = ok(
        &router,
        "DescribeConnectionType",
        &json!({ "ConnectionType": &held }),
    )
    .await;
    assert_eq!(
        read["ConnectionType"].as_str(),
        Some(held.as_str()),
        "case the registration still held: a described type reports its own name, got {read}"
    );
    for shipped in SHIPPED {
        let read = ok(
            &router,
            "DescribeConnectionType",
            &json!({ "ConnectionType": shipped }),
        )
        .await;
        assert_eq!(
            read["ConnectionType"].as_str(),
            Some(shipped),
            "case {shipped:?}: a connector the service publishes reports its own name, got \
             {read}"
        );
    }
}

/// The DELETE's absence sentence is its own: it names the type the request addressed and ends
/// in no period, whichever namespace that name is in — a name of the account's registry that
/// holds no registration and a connector the service publishes (which is no registration of
/// this account) alike.
#[tokio::test]
async fn a_delete_words_an_absence_in_its_own_sentence() {
    let router = emulator();

    let held = format!("{PREFIX}KEPT");
    ok(&router, "RegisterConnectionType", &registration(&held)).await;

    // (case, the name deleted)
    let mut rows: Vec<(&str, String)> = vec![
        (
            "a registry name nothing ever registered",
            format!("{PREFIX}NOTHING-HERE"),
        ),
        (
            "a registry name differing from a held one only in case",
            format!("{PREFIX}kept"),
        ),
        (
            "a token outside the registry nobody publishes",
            "SIM-NO-SUCH-CONNECTION-TYPE".to_string(),
        ),
    ];
    for shipped in SHIPPED {
        rows.push(("a connector the service publishes", shipped.to_string()));
    }

    for (case, name) in &rows {
        let (status, body) = delete(&router, name).await;
        assert_eq!(
            status, 400,
            "case {case:?} ({name:?}): expected 400, got {status} with {body}"
        );
        assert!(
            error_code(&body).ends_with("EntityNotFoundException"),
            "case {case:?} ({name:?}): expected EntityNotFoundException, got {:?} in {body}",
            error_code(&body)
        );
        let expected = delete_refusal(name);
        assert_eq!(
            error_message(&body),
            expected,
            "case {case:?} ({name:?}): expected Message {expected:?}, got {:?}",
            error_message(&body)
        );
        assert!(
            !error_message(&body).ends_with('.'),
            "case {case:?} ({name:?}): the delete's sentence carries no trailing period, got \
             {:?}",
            error_message(&body)
        );
    }

    // The registration the deletes above did not address is still there, and so is every
    // connector the service publishes: a refused delete removed nothing.
    let read = ok(
        &router,
        "DescribeConnectionType",
        &json!({ "ConnectionType": &held }),
    )
    .await;
    assert_eq!(
        read["ConnectionType"].as_str(),
        Some(held.as_str()),
        "case the registration still held: a refused delete must leave it readable, got {read}"
    );
    for shipped in SHIPPED {
        let (status, read) = describe(&router, shipped).await;
        assert_eq!(
            status, 200,
            "case {shipped:?}: a refused delete must leave the connector readable, got \
             {status} with {read}"
        );
    }
}

/// The three wordings of this surface are three different sentences: the read's two namespaces
/// and the delete's template, each read off the wire for the SAME name, so a client can tell
/// from the sentence alone which namespace it addressed and which operation refused it.
#[tokio::test]
async fn the_three_absence_wordings_of_the_surface_stay_distinguishable() {
    let router = emulator();

    // (case, the name, the sentence the read answers for it)
    let rows: Vec<(&str, String, &str)> = vec![
        (
            "a name of the account's registry",
            format!("{PREFIX}ABSENT"),
            DOES_NOT_EXIST,
        ),
        (
            "a name outside it",
            "SIM-ABSENT-CONNECTION-TYPE".to_string(),
            NOT_AVAILABLE,
        ),
    ];

    let mut read_sentences: Vec<String> = Vec::new();
    for (case, name, expected) in &rows {
        let (_, read) = describe(&router, name).await;
        let read_message = error_message(&read);
        assert_eq!(
            read_message, *expected,
            "case {case:?} ({name:?}): expected the read's Message {expected:?}, got \
             {read_message:?}"
        );

        let (_, deleted) = delete(&router, name).await;
        let delete_message = error_message(&deleted);
        assert_eq!(
            delete_message,
            delete_refusal(name),
            "case {case:?} ({name:?}): expected the delete's Message {:?}, got \
             {delete_message:?}",
            delete_refusal(name)
        );
        assert_ne!(
            read_message, delete_message,
            "case {case:?} ({name:?}): the read and the delete must not answer one sentence, \
             got {read_message:?} from both"
        );
        read_sentences.push(read_message);
    }

    assert_ne!(
        read_sentences[0], read_sentences[1],
        "the two namespaces must not answer one sentence, got {:?} from both",
        read_sentences[0]
    );
}
