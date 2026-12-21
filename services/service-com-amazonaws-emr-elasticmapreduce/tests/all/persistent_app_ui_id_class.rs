// SPDX-License-Identifier: CC0-1.0

//! Which refusal a persistent-application-UI or notebook-execution id gets, end to end over
//! the wire.
//!
//! Every case drives the real HTTP path — `POST /` with
//! `X-Amz-Target: ElasticMapReduce.<Op>` and an `awsJson1_1` body — through the harness
//! `tests/all/job_flow_lifecycle.rs` owns, so these are the same bytes an SDK client sends.
//!
//! THE RULE. An input member that names a resource by an id Amazon EMR MINTED is judged
//! against the class those ids are drawn from — their characters as well as their width —
//! before any lookup, and the two outcomes are two different error CLASSES:
//!
//! 1. a value OUTSIDE that class names no resource the service could ever hold, and is
//!    refused as a bad REQUEST: HTTP 400 `ValidationException` stating the member as a
//!    validator member path spells it and the value as that member's refusals quote it —
//!    `<member> '<value>' is not valid.`;
//! 2. a value INSIDE it is an identifier, so it reaches the surface that resolves it, which
//!    answers in its own refusal class: the notebook-execution read and the
//!    persistent-application-UI DESCRIBE answer their backend's own does-not-exist sentence
//!    under this service's modelled client error `InvalidRequestException`, while the
//!    presigned-URL read judges the value against the FORM this surface MINTS its ids in and
//!    answers for the member the backend that serves it names such an id by
//!    (`ProfilerId is not valid.`), or — for an id OF that form the account holds no interface
//!    under — that no interface was named at all (`PersistentAppUIType is not valid.`). Either
//!    way the id is answered for before the request's other members are judged.
//!
//! The rows span what the rule generalises over: which member carries the id (the two
//! persistent-application-UI reads and the notebook-execution read), which characters put a
//! value outside the class (a control character, a tab the member's own `@pattern` admits, a
//! character outside the Basic Multilingual Plane), the width each side of the widest id its
//! surface serves and of the width it mints, and the members a request carries BESIDE the id
//! (the interface type, the application selector) at and past their own modelled bounds.

use serde_json::{json, Value};

use crate::input_refusals::error_message;
use crate::job_flow_lifecycle::{assert_refused, Emr};

/// The request-validation envelope's `__type`: the layer that answers for a value no id of
/// the member it came in on could be.
const REQUEST_VALIDATION: &str = "ValidationException";

/// The client error Amazon EMR funnels its own resource refusals through.
const SERVICE_ERROR: &str = "InvalidRequestException";

/// The widest value the persistent-application-UI surface serves for the id it resolves:
/// RECORDED, and narrower than that member's modelled `@length` of 256.
const LONGEST_PERSISTENT_APP_UI_ID: usize = 130;

/// The width of an id the persistent-application-UI surface MINTS: its prefix and a body of
/// thirteen uppercase base-36 digits, which is what `CreatePersistentAppUI` hands back.
const MINTED_PERSISTENT_APP_UI_ID_WIDTH: usize = 15;

/// The `@length` maximum `XmlStringMaxLen256` declares, which the application selector
/// targets (`smithy_query(query="operation", operation="GetPersistentAppUIPresignedURL")`).
const XML_STRING_MAX_LEN_256: usize = 256;

/// Every `PersistentAppUIType` the model declares
/// (`smithy_query(query="shape", shape="PersistentAppUIType")`).
const PERSISTENT_APP_UI_TYPES: [&str; 3] = ["SHS", "TEZ", "YTS"];

/// The characters that put a value outside the class a minted id is drawn from: two control
/// characters the member's own `@pattern` also excludes, the TAB that pattern ADMITS, and a
/// character outside the Basic Multilingual Plane.
const OUTSIDE_THE_CLASS: [char; 5] = ['\u{7}', '\u{2}', '\t', '\u{ffff}', ' '];

/// `prefix` padded with the characters an EMR-minted id is drawn from until the whole value
/// is `characters` long.
fn id_of_length(prefix: &str, characters: usize) -> String {
    format!(
        "{prefix}{}",
        "Z".repeat(characters.saturating_sub(prefix.chars().count()))
    )
}

/// RULE 1 on each read that resolves such an id: a character outside the class refuses the
/// request, naming the member and quoting the value — the persistent-application-UI surface
/// under the cluster prefix it judges such an id as, every other member as the request sent
/// it.
#[tokio::test]
async fn an_id_carrying_a_character_outside_the_class_is_refused_naming_its_member() {
    let emr = Emr::new();

    for outside in OUTSIDE_THE_CLASS {
        // (the operation, the member, the member path, the id sent, the value quoted back)
        let rows: Vec<(&str, &str, &str, String, String)> = vec![
            (
                "DescribeNotebookExecution",
                "NotebookExecutionId",
                "notebookExecutionId",
                format!("ex-5NHW8Q{outside}Z3TRMB"),
                format!("ex-5NHW8Q{outside}Z3TRMB"),
            ),
            (
                "DescribePersistentAppUI",
                "PersistentAppUIId",
                "persistentAppUIId",
                format!("p-5NHW8Q{outside}Z3TRMB"),
                format!("j-5NHW8Q{outside}Z3TRMB"),
            ),
            (
                "GetPersistentAppUIPresignedURL",
                "PersistentAppUIId",
                "persistentAppUIId",
                format!("p-5NHW8Q{outside}Z3TRMB"),
                format!("j-5NHW8Q{outside}Z3TRMB"),
            ),
        ];

        for (operation, member, path, sent, quoted) in rows {
            let case = format!("{operation} with {outside:?} in its {member}");
            let (status, payload) = emr.call(operation, json!({ member: &sent })).await;
            assert_refused(&case, status, &payload, REQUEST_VALIDATION);
            assert_eq!(
                error_message(&payload),
                format!("{path} '{quoted}' is not valid."),
                "case {case:?}: expected the member-named refusal, got {payload}"
            );
        }
    }
}

/// RULE 1 and RULE 2 at the boundary between them: a persistent-application-UI id of admitted
/// characters reaches the SURFACE up to the widest value that surface serves, and is refused by
/// the shared class as an id that is not valid past it — on both reads of that resource, each
/// answering a value that reached it in its own refusal class.
#[tokio::test]
async fn a_persistent_app_ui_id_reaches_the_lookup_up_to_the_width_its_surface_serves() {
    let emr = Emr::new();

    for operation in ["DescribePersistentAppUI", "GetPersistentAppUIPresignedURL"] {
        for width in [2, 15, LONGEST_PERSISTENT_APP_UI_ID] {
            let id = id_of_length("p-", width);
            let case = format!("{operation} with a {width}-character id no account minted");
            let mut request = json!({ "PersistentAppUIId": &id });
            if operation == "GetPersistentAppUIPresignedURL" {
                request["PersistentAppUIType"] = json!("SHS");
            }
            let (status, payload) = emr.call(operation, request).await;
            let said = error_message(&payload);
            if operation == "GetPersistentAppUIPresignedURL" {
                // The presigned-URL read judges the id on the FORM this surface mints, so a
                // value of another width names no profiler at all, while the one of the minted
                // form names no interface to open.
                assert_refused(&case, status, &payload, REQUEST_VALIDATION);
                let expected = match width == MINTED_PERSISTENT_APP_UI_ID_WIDTH {
                    true => "PersistentAppUIType is not valid.",
                    false => "ProfilerId is not valid.",
                };
                assert_eq!(
                    said, expected,
                    "case {case:?}: expected the member-named refusal, got {payload}"
                );
                continue;
            }
            assert_refused(&case, status, &payload, SERVICE_ERROR);
            assert!(
                said.starts_with(&format!("PersistentAppUI with ID '{id}' does not exist")),
                "case {case:?}: expected the backend's does-not-exist refusal, got {said:?}"
            );
            assert!(
                said.contains("Service: EMRProfilers")
                    && said.contains("Error Code: InvalidRequestException")
                    && said.ends_with("; Proxy: null)"),
                "case {case:?}: expected the backend's own detail, got {said:?}"
            );
        }

        for width in [
            LONGEST_PERSISTENT_APP_UI_ID + 1,
            XML_STRING_MAX_LEN_256,
            XML_STRING_MAX_LEN_256 + 1,
        ] {
            let id = id_of_length("p-", width);
            let case = format!("{operation} with a {width}-character id");
            let mut request = json!({ "PersistentAppUIId": &id });
            if operation == "GetPersistentAppUIPresignedURL" {
                request["PersistentAppUIType"] = json!("SHS");
            }
            let (status, payload) = emr.call(operation, request).await;
            assert_refused(&case, status, &payload, REQUEST_VALIDATION);
            let quoted = format!("j-{}", &id["p-".len()..]);
            assert_eq!(
                error_message(&payload),
                format!("persistentAppUIId '{quoted}' is not valid."),
                "case {case:?}: expected the member-named refusal, got {payload}"
            );
        }
    }
}

/// RULE 2 on the members a presigned-URL read carries BESIDE the id: a member the request
/// itself got wrong is answered for before the id is resolved — an absent
/// `PersistentAppUIType` names no interface whatever the account holds — while every member
/// the request got RIGHT leaves the id's own refusal in place: each modelled interface type, an
/// application selector at its modelled maximum, past it, and carrying a character its
/// `@pattern` does not admit.
#[tokio::test]
async fn the_presigned_url_read_resolves_its_id_before_the_members_beside_it() {
    let emr = Emr::new();
    let id = id_of_length("p-", MINTED_PERSISTENT_APP_UI_ID_WIDTH);

    let mut requests: Vec<(String, Value)> = Vec::new();
    for ui_type in PERSISTENT_APP_UI_TYPES {
        requests.push((
            format!("the unknown id with the type {ui_type}"),
            json!({ "PersistentAppUIId": &id, "PersistentAppUIType": ui_type }),
        ));
    }
    for (what, application) in [
        (
            "an application at its modelled maximum",
            "a".repeat(XML_STRING_MAX_LEN_256),
        ),
        (
            "an application past its modelled maximum",
            "a".repeat(XML_STRING_MAX_LEN_256 + 1),
        ),
        (
            "an application carrying a control character",
            "application_1700000000000_0001\u{7}".to_string(),
        ),
    ] {
        requests.push((
            format!("the unknown id with {what}"),
            json!({
                "PersistentAppUIId": &id,
                "PersistentAppUIType": "SHS",
                "ApplicationId": application,
            }),
        ));
    }

    for (case, request) in &requests {
        let (status, payload) = emr
            .call("GetPersistentAppUIPresignedURL", request.clone())
            .await;
        assert_refused(case, status, &payload, REQUEST_VALIDATION);
        let said = error_message(&payload);
        assert_eq!(
            said, "PersistentAppUIType is not valid.",
            "case {case:?}: expected the refusal of the interface the request named, got {said:?}"
        );
    }

    // The other side of that boundary: an id that is no id of the minted form at all is
    // answered for the VALUE rather than for the interface, whatever the members beside it
    // carry.
    for malformed in ["p-", "p-lowercase00000", &format!("{id}X")] {
        let case = format!("the malformed id {malformed:?}");
        let (status, payload) = emr
            .call(
                "GetPersistentAppUIPresignedURL",
                json!({ "PersistentAppUIId": malformed, "PersistentAppUIType": "SHS" }),
            )
            .await;
        assert_refused(&case, status, &payload, REQUEST_VALIDATION);
        assert_eq!(
            error_message(&payload),
            "ProfilerId is not valid.",
            "case {case:?}: expected the id's own refusal, got {payload}"
        );
    }

    // The other side of that boundary: a TYPE outside the modelled value set, and a request
    // naming no type at all, are refused for the member they came in on — before the id is
    // resolved, because no value of that member names an interface this call could open.
    for outside in ["SPARK", "shs"] {
        let case = format!("the unknown id with the type {outside:?}");
        let (status, payload) = emr
            .call(
                "GetPersistentAppUIPresignedURL",
                json!({ "PersistentAppUIId": &id, "PersistentAppUIType": outside }),
            )
            .await;
        assert_refused(&case, status, &payload, REQUEST_VALIDATION);
        assert_eq!(
            error_message(&payload),
            "PersistentAppUIType is not valid.",
            "case {case:?}: expected the type's own refusal, got {payload}"
        );
    }
    let case = "the unknown id with no type at all";
    let (status, payload) = emr
        .call(
            "GetPersistentAppUIPresignedURL",
            json!({ "PersistentAppUIId": &id }),
        )
        .await;
    assert_refused(case, status, &payload, REQUEST_VALIDATION);
    assert_eq!(
        error_message(&payload),
        "PersistentAppUIType is not valid.",
        "case {case:?}: expected the type's own refusal, got {payload}"
    );
}
