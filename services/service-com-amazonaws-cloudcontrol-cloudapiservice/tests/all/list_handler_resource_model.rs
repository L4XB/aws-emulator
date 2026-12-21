// SPDX-License-Identifier: CC0-1.0

//! What a LISTING of a resource type whose `list` handler needs the request to name something
//! answers, and what an action a type's provider declares no handler for answers.
//!
//! The rules this suite holds the service to:
//!
//! 1. **A listing is the resource type's `list` handler being called, and a provider declares
//!    what that handler cannot be called without — the `required` of the `handlerSchema` its
//!    provider definition schema states under `handlers.list` — so a `ListResources` whose
//!    `ResourceModel` does not carry one of those properties is refused with the modelled
//!    `InvalidRequestException`, naming the type, that handler's input and the property the
//!    validator looked for, rather than answered with a page.** An empty page would say "the
//!    account holds none of this type", which is a different fact from "this type is
//!    enumerated through a resource you have to name", and inventory tooling acts on it.
//! 2. **An action whose handler the type's provider does not declare is refused with
//!    `UnsupportedActionException` before the identifier is resolved, so no resource operation
//!    request is opened for it** — the gate `unsupported_actions` states, here over the two AWS
//!    Lake Formation types whose providers declare no `update` handler, since every property of
//!    a grant and of a tag association is part of the resource itself.
//!
//! The rows differ along what the request carried (no model at all, an empty model, a model of
//! another property, the required property, the required property beside another) and along the
//! type and the action. The controls are the listings that stay served: a type whose list
//! handler requires nothing, and the same requiring type once the model names what it needs.

use serde_json::{json, Value};

use super::emulator::{code, descriptions, message, progress, Emulator};
use super::unsupported_actions::{assert_unsupported, inert_patch};

/// The type whose list handler is called with the Data Catalog resource the tag associations
/// are on: its provider's `handlers.list.handlerSchema` requires `Resource`.
const TAG_ASSOCIATION: &str = "AWS::LakeFormation::TagAssociation";

/// The type whose provider declares no `update` handler: a grant of Data Catalog permissions to
/// a principal, which the owning service grants and revokes rather than changes in place.
const PRINCIPAL_PERMISSIONS: &str = "AWS::LakeFormation::PrincipalPermissions";

/// A type whose list handler requires nothing of the model, read through the service that owns
/// its resources — the control the first rule turns on.
const LOG_GROUP: &str = "AWS::Logs::LogGroup";

/// The status this service answers a refusal with.
const REFUSAL_STATUS: u16 = 400;

/// The message Cloud Control API refuses a listing of `type_name` whose model does not carry
/// `property` with. The two spaces before the validator's clause are the recorded wording's own.
///
/// The one restatement of that wording this test target holds: the suite that states the rule
/// over the whole handler catalogue (`super::catalogued_type_registry_records`) reads it from here
/// rather than writing it again.
pub(crate) fn missing_input(type_name: &str, property: &str) -> String {
    format!(
        "Missing or invalid ResourceModel property in {type_name} list handler request \
         input.Required property:  (#: required key [{property}] not found)"
    )
}

#[tokio::test]
async fn a_listing_whose_model_the_list_handler_needs_is_refused_without_it() {
    let emulator = Emulator::with_cloudwatch_logs();
    // (case, the type, the model the request carried, the property the refusal must name)
    let refused: Vec<(&str, &str, Option<Value>, &str)> = vec![
        ("no resource model at all", TAG_ASSOCIATION, None, "Resource"),
        (
            "an empty resource model",
            TAG_ASSOCIATION,
            Some(json!({})),
            "Resource",
        ),
        (
            "a model naming another property of the type",
            TAG_ASSOCIATION,
            Some(json!({ "LFTags": [] })),
            "Resource",
        ),
        // The sibling type whose list handler schema records the same requirement: a grant is
        // enumerated for the resource it is on, so the refusal names that type and the same key.
        (
            "a grant listing naming no resource",
            PRINCIPAL_PERMISSIONS,
            None,
            "Resource",
        ),
        (
            "a grant listing naming only the principal",
            PRINCIPAL_PERMISSIONS,
            Some(json!({ "Principal": { "DataLakePrincipalIdentifier": "arn:aws:iam::000000000000:role/analyst" } })),
            "Resource",
        ),
    ];

    for (case, type_name, model, property) in refused {
        let (status, body) = emulator
            .cc(
                "ListResources",
                Emulator::list_request(type_name, None, None, model.as_ref()),
            )
            .await;
        assert_eq!(
            status, REFUSAL_STATUS,
            "case {case:?}: expected HTTP {REFUSAL_STATUS}, got {status} with body {body:?}"
        );
        assert!(
            code(&body).contains("InvalidRequestException"),
            "case {case:?}: expected InvalidRequestException, got {:?}",
            code(&body)
        );
        let expected = missing_input(type_name, property);
        assert_eq!(
            message(&body),
            expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            message(&body)
        );
    }

    // The controls: a listing that names what the handler needs is served, and so is a type
    // whose list handler requires nothing of the model at all.
    let served: Vec<(&str, &str, Option<Value>)> = vec![
        (
            "the resource the associations are on",
            TAG_ASSOCIATION,
            Some(json!({ "Resource": { "Database": { "Name": "sales" } } })),
        ),
        (
            "that resource beside another property",
            TAG_ASSOCIATION,
            Some(json!({
                "Resource": { "Table": { "DatabaseName": "sales", "Name": "orders" } },
                "LFTags": [],
            })),
        ),
        (
            "a grant listing naming the resource its grants are on",
            PRINCIPAL_PERMISSIONS,
            Some(json!({ "Resource": { "Database": { "Name": "sales" } } })),
        ),
        ("a log group listing carrying no model", LOG_GROUP, None),
        (
            "a log group listing carrying an empty model",
            LOG_GROUP,
            Some(json!({})),
        ),
    ];
    for (case, type_name, model) in served {
        let (status, body) = emulator
            .cc(
                "ListResources",
                Emulator::list_request(type_name, None, None, model.as_ref()),
            )
            .await;
        assert_eq!(
            (status, code(&body)),
            (200, String::new()),
            "case {case:?}: expected the listing to be served, got {body:?}"
        );
        assert!(
            descriptions(&body).is_empty(),
            "case {case:?}: nothing was created, so the page must be empty, got {body:?}"
        );
    }
}

#[tokio::test]
async fn an_action_these_types_declare_no_handler_for_opens_no_request() {
    let emulator = Emulator::new();
    // Both types' providers declare create, read, delete and list and NO update handler, so
    // the patch is refused as an action the type does not support — whatever the identifier
    // names, since the gate precedes resolving it. The rows differ along the type and along
    // the identifier's form: a compound one of the kind a grant answers to, and a name.
    let rows = [
        (
            "a grant of Data Catalog permissions",
            PRINCIPAL_PERMISSIONS,
            "000000000000|sim2real-xsvc-lfpp-376ddb5fff24",
        ),
        (
            "an association of tags with a Data Catalog resource",
            TAG_ASSOCIATION,
            "sales-database",
        ),
    ];

    for (case, type_name, identifier) in rows {
        let (status, body) = emulator
            .update(type_name, identifier, &inert_patch(), None)
            .await;
        assert_unsupported(status, &body, type_name, "UPDATE", case);
        assert!(
            progress(&body).is_null(),
            "case {case:?}: a refused patch opens no resource operation, got {body:?}"
        );
        // "This type cannot be updated" is not "your resource does not exist": the refusal must
        // not be the handler's not-found verdict either.
        assert!(
            !message(&body).contains("HandlerErrorCode"),
            "case {case:?}: expected the action gate's refusal rather than a handler verdict, \
             got {:?}",
            message(&body)
        );
    }

    // And no resource operation request was opened by any of them: the refusals reached no
    // handler, so there is nothing for a caller to poll.
    let listed = emulator.cc_ok("ListResourceRequests", json!({})).await;
    let opened = listed["ResourceRequestStatusSummaries"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert!(
        opened.is_empty(),
        "case \"the requests the refusals opened\": expected none, got {opened:?}"
    );
}

#[tokio::test]
async fn these_types_are_registry_records_rather_than_absent_types() {
    let emulator = Emulator::new();
    // The registry holds a record for every type whose handler block the workspace records, so
    // an operation naming one of them is never refused as a type that cannot be found: a read
    // of a resource nothing created reports the RESOURCE absent, which is what tells a caller
    // its type name was right. The status is the one the recorded wire responses of this
    // service carry for a not-found (`not_found_refusal_status`).
    for type_name in [TAG_ASSOCIATION, PRINCIPAL_PERMISSIONS] {
        let (status, body) = emulator.get(type_name, "nothing-created-this").await;
        assert_eq!(
            status, REFUSAL_STATUS,
            "case {type_name:?}: expected HTTP {REFUSAL_STATUS}, got {status} with body {body:?}"
        );
        assert!(
            code(&body).contains("ResourceNotFoundException"),
            "case {type_name:?}: expected the resource reported absent rather than the type, \
             got {:?}",
            code(&body)
        );
    }
}
