// SPDX-License-Identifier: CC0-1.0

//! The set of actions this service serves, read off its Smithy model, end to end over the
//! awsQuery wire.
//!
//! RULE: an awsQuery service serves exactly the operations its model binds to the service
//! shape — every one of them is dispatched and answered in that operation's own envelope
//! (`<{Action}Response>` on success, the protocol's `<ErrorResponse>` on a refusal), and an
//! `Action` the model binds to nothing is refused with the protocol's own 400
//! `InvalidAction` (`src/service.rs`: "query -> 400 InvalidAction"). A modelled operation
//! that is answered `InvalidAction` is on the wire indistinguishable from an action that
//! does not exist, so a client cannot tell "not implemented here" from "no such API".
//!
//! This is the rule a MODEL UPDATE can break in either direction: an operation the upstream
//! model gains is unroutable until a handler file binds it (`src/ops/SKIPPED_STUBS.md`
//! calls that state modeled-but-unwired), and one it drops must stop being served. So the
//! table is not written here: it is the model's own bound-operation list, whatever the
//! current model declares, so the next update is checked by the same rows.
//!
//! What this suite deliberately does NOT assert is WHICH answer each operation gives — a
//! success, a modelled refusal, the centralized walk's `ValidationError` for an input it
//! sent none of, or the scaffold's 501 `NotImplemented`. Those belong to each operation's
//! own suite; what belongs here is that the request reached the operation at all, and that
//! whatever it answered is a complete document of this service's own envelope — naming the
//! request it answers, as every response of this service does.
//!
//! Every assertion drives a `MultiServiceRouter` holding this service over one shared
//! `InMemoryEngine`, exactly as the production router does, so an assertion here is an
//! assertion about what a client on the socket sees. The awsQuery harness is the one
//! `tests/all/user_lifecycle.rs` owns and every suite in this crate shares.

use std::collections::BTreeSet;

use crate::error_envelope_request_id::is_request_id;
use crate::user_lifecycle::{call, element, error_code, router};

/// The awsQuery code the protocol answers a request naming no modelled action with.
const UNROUTABLE_CODE: &str = "InvalidAction";

/// This crate's upstream Smithy model, the same file `build.rs` and the `smithy` macros
/// read, embedded at compile time so the suite reads nothing off the disk when it runs.
const MODEL: &str =
    include_str!("../../smithy-model/com-amazonaws-iam-awsidentitymanagementv20100508.json");

/// The operations the model binds to its service shape, in declaration order.
///
/// Read off the model itself — the `operations` of the one shape whose `type` is `service` —
/// rather than listed here, so the rows are the current model's own and an operation an
/// update adds or removes changes them without this file being touched.
fn bound_actions() -> Vec<String> {
    let model: serde_json::Value = serde_json::from_str(MODEL)
        .unwrap_or_else(|error| panic!("the service's model must be JSON: {error}"));
    let shapes = model["shapes"]
        .as_object()
        .expect("the service's model must declare shapes");
    let mut actions = Vec::new();
    for (shape_id, shape) in shapes {
        if shape["type"] != "service" {
            continue;
        }
        let bound = shape["operations"]
            .as_array()
            .unwrap_or_else(|| panic!("the service shape {shape_id} must bind operations"));
        for operation in bound {
            let target = operation["target"]
                .as_str()
                .unwrap_or_else(|| panic!("a bound operation of {shape_id} must name a target"));
            // An absolute shape id is `<namespace>#<name>`; the action on the wire is the
            // name alone.
            let name = target.rsplit('#').next().unwrap_or(target);
            actions.push(name.to_string());
        }
    }
    actions
}

/// The name of the body's root element, with the XML prolog and the element's own
/// attributes (the protocol's namespace) left out.
fn root_element(body: &str) -> &str {
    let mut rest = body.trim_start();
    // A prolog or a doctype, if the serializer wrote one.
    while let Some(after) = rest.strip_prefix("<?").or_else(|| rest.strip_prefix("<!")) {
        let end = after
            .find('>')
            .unwrap_or_else(|| panic!("an unterminated prolog in {body}"));
        rest = after[end + 1..].trim_start();
    }
    let opened = rest
        .strip_prefix('<')
        .unwrap_or_else(|| panic!("expected an XML document, got {body}"));
    let end = opened
        .find(|character: char| character == '>' || character.is_whitespace())
        .unwrap_or_else(|| panic!("an unterminated root element in {body}"));
    &opened[..end]
}

/// RULE: every operation the model binds is dispatched by this service — answered in that
/// operation's own success envelope or in the protocol's error envelope, and never with the
/// `InvalidAction` that names an action the service does not have.
///
/// The rows are the model's whole bound-operation list, so every operation is covered rather
/// than the handful any one issue cited.
#[tokio::test]
async fn every_action_the_model_binds_is_dispatched() {
    let actions = bound_actions();
    assert!(
        actions.len() > 1,
        "expected the model to bind the service's operations, read {actions:?}"
    );
    let distinct: BTreeSet<&String> = actions.iter().collect();
    assert_eq!(
        distinct.len(),
        actions.len(),
        "expected each operation to be bound once, got {} of {}",
        distinct.len(),
        actions.len()
    );

    let router = router();
    // Every operation the model binds is asked, and the ones that are not dispatched are
    // collected rather than failing the run on the first: the finding is WHICH of the
    // model's operations the service does not serve, and that is the whole list.
    let mut unrouted: Vec<String> = Vec::new();
    for action in &actions {
        // No parameters: what is under test is the DISPATCH, so every operation is sent the
        // same request and whichever answer it gives — its own, the walk's refusal of an
        // input it did not get, or the scaffold's 501 — is equally fine.
        let (status, body) = call(&router, action, &[]).await;
        let root = root_element(&body);
        if status == 200 {
            assert_eq!(
                root,
                format!("{action}Response"),
                "case {action:?}: expected the operation's own response wrapper, got \
                 {status}: {body}"
            );
            continue;
        }
        assert_eq!(
            root, "ErrorResponse",
            "case {action:?}: expected the protocol's error envelope, got {status}: {body}"
        );
        let request_id = element(&body, "RequestId");
        assert!(
            is_request_id(&request_id),
            "case {action:?}: expected the answer to name the request, got {request_id:?} in \
             {body}"
        );
        if error_code(&body) == UNROUTABLE_CODE {
            unrouted.push(action.clone());
        }
    }
    assert!(
        unrouted.is_empty(),
        "the model binds these operations, so each must be dispatched rather than refused \
         as an action this service does not have, got {} of {} unrouted: {unrouted:?}",
        unrouted.len(),
        actions.len()
    );
}

/// One row of the negative table: a name that is not an action this model binds.
struct UnboundAction {
    case: &'static str,
    action: &'static str,
}

/// RULE: an `Action` the model binds to nothing is refused with the protocol's 400
/// `InvalidAction`, whatever it is spelled like — so the set of served actions is the
/// model's own and not a prefix match, a case fold or a catch-all.
///
/// The rows differ along the FORM of the wrong name: a misspelling of a bound action, a bound
/// action in another case, a bound action with a suffix, an operation of another AWS service,
/// and a name belonging to no API at all.
#[tokio::test]
async fn an_action_the_model_binds_to_nothing_is_refused() {
    let rows = &[
        UnboundAction {
            case: "a misspelling of a bound action",
            action: "ListUser",
        },
        UnboundAction {
            case: "a bound action in another case",
            action: "listusers",
        },
        UnboundAction {
            case: "a bound action carrying a suffix",
            action: "ListUsersV2",
        },
        UnboundAction {
            case: "an operation of another AWS service",
            action: "AssumeRole",
        },
        UnboundAction {
            case: "a name belonging to no API",
            action: "NotAnActionThisModelDeclares",
        },
    ];
    let bound: BTreeSet<String> = bound_actions().into_iter().collect();
    let router = router();
    for UnboundAction { case, action } in rows {
        assert!(
            !bound.contains(*action),
            "case {case:?}: the row is only a row while the model binds no {action:?}"
        );
        let (status, body) = call(&router, action, &[]).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 for {action:?}, got {status}: {body}"
        );
        assert_eq!(
            root_element(&body),
            "ErrorResponse",
            "case {case:?}: expected the protocol's error envelope, got {body}"
        );
        assert_eq!(
            error_code(&body),
            UNROUTABLE_CODE,
            "case {case:?}: expected {UNROUTABLE_CODE} for {action:?}, got {body}"
        );
    }
}
