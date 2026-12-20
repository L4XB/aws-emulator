// SPDX-License-Identifier: CC0-1.0

//! What `UpdateGateway` answers when the gateway it is told to change is not there, driven end
//! to end over the shared wire harness in [`crate::ecs_wire`].
//!
//! The rule under test: a `gateway` reference in one of the two forms the member documents that
//! resolves to no gateway of this account is refused by the UPDATE according to what the
//! reference left to RESOLVE, exactly as this surface's delete of such a reference is. A
//! reference that identified ONE gateway resource and resolved nothing all the same — a complete
//! gateway ARN, which spells the Region, the account, the gateway's name and the id minted with
//! it, or either form of a gateway this account HELD and has deleted ("After you delete a
//! gateway, subsequent requests for it return a GatewayNotFoundException") — is the gateway that
//! is not there, so it earns the modelled `GatewayNotFoundException`
//! (`smithy_query(query="operation",operation="UpdateGateway")`,
//! which declares the shape as a client error at HTTP 400: "The specified gateway wasn't found.
//! Check that the gateway name or ARN is correct and that the gateway exists in your account and
//! Region"), carrying the one sentence this surface words that class with, which names the
//! reference the request carried and nothing else. A NAME this account merely holds no gateway
//! under — which names a gateway only once Amazon ECS has resolved it among the ones the caller
//! may see — earns instead the one sentence this surface publishes for a gateway it will not act
//! on, which conflates "you may not" with "there is none" so a caller cannot probe for gateways
//! it cannot see.
//!
//! The table spans the ways a WELL-FORMED reference resolves nothing — a name this account never
//! held, a name at the boundary of the name rule, a name whose gateway it held and deleted, and
//! each of the two in the ARN form — CROSSED with what else the request asks for, since the
//! refusal is the LOOKUP's and not any member's: an update naming the role, one naming a
//! configuration, one naming each of the two `propagateTags` the enum publishes, and one naming
//! deletion protection. The contrast rows send the same condition through the sibling read,
//! which answers the conflated refusal for a reference of either kind, and through the
//! delete, which splits them the same way the update does.
//!
//! Every case goes through the same front door a client uses, so nothing reaches into the state
//! struct, and the suite closes by showing the refused updates wrote nothing and that the
//! gateway the account DOES hold still takes an update.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    gateway_arn_of, ok, poll_until, refusal, service, string, with_members,
};
use crate::express_gateway_services::infrastructure_role;

/// The gateway this account holds throughout, and the one it creates and deletes so a reference
/// to a gateway whose lifecycle the account ENDED is in the table beside one it never held.
const HELD: &str = "edge";
const RETIRED: &str = "retired";

/// The class the UPDATE and the DELETE answer for a reference that identified one gateway
/// resource and resolved nothing all the same — a complete gateway ARN, or either form of a
/// gateway this account HELD and deleted ("After you delete a gateway, subsequent requests for it
/// return a GatewayNotFoundException") — and the sentence they word that class with: fixed text
/// with the reference the request carried after it.
const GATEWAY_NOT_FOUND: &str = "GatewayNotFoundException";
fn gateway_not_found(reference: &str) -> String {
    format!("Gateway not found: {reference}")
}

/// The refusal this surface publishes for a reference it will not act on — the UPDATE, the READ
/// and a delete of a NAME this account holds no gateway under: ONE sentence conflating "you may
/// not" with "there is none".
const ACCESS_DENIED: &str = "AccessDeniedException";
const REFERENCE_DENIED: &str = "You are not authorized to perform this operation on the \
                                specified gateway, or it does not exist.";

// The status this surface answers that refusal with — the 400 of a client error, not the 403
// the modelled shape's `@httpError` declares — is what `refusal` itself asserts.

/// Create one gateway with deletion protection off — so it can be deleted, and so a refused
/// update is the identifier's doing rather than a setting of the gateway's — and answer its ARN.
async fn create_gateway(router: &MultiServiceRouter, name: &str, case: &str) -> String {
    let created = ok(
        router,
        "CreateGateway",
        json!({
            "name": name,
            "infrastructureRoleArn": infrastructure_role(),
            "deletionProtection": false,
            "configuration": { "hostSharedAlb": { "maxAlbCount": 4 } },
        }),
        case,
    )
    .await;
    gateway_arn_of(&created, name, case)
}

/// The references that are well formed and resolve no gateway, each with the error code and the
/// sentence it earns: the ARN of the gateway the account holds is read for its shape, so each ARN
/// row differs from one that WOULD resolve only in the gateway it names.
fn unresolved(held: &str, retired: &str) -> Vec<(String, String, &'static str, String)> {
    // `RESOURCE_NAME_PATTERN`: up to 255 letters, numbers, underscores and hyphens, so a name of
    // exactly 255 is a name the account could hold a gateway under.
    let longest = "g".repeat(255);
    vec![
        (
            "a name this account never held".to_string(),
            "never-made".to_string(),
            ACCESS_DENIED,
            REFERENCE_DENIED.to_string(),
        ),
        (
            "a name at the length a name may carry".to_string(),
            longest.clone(),
            ACCESS_DENIED,
            REFERENCE_DENIED.to_string(),
        ),
        (
            "the name of a gateway this account deleted".to_string(),
            RETIRED.to_string(),
            GATEWAY_NOT_FOUND,
            gateway_not_found(RETIRED),
        ),
        (
            "an ARN whose gateway this account never held".to_string(),
            held.replace(&format!("gateway/{HELD}/"), "gateway/never-made/"),
            GATEWAY_NOT_FOUND,
            gateway_not_found(&held.replace(&format!("gateway/{HELD}/"), "gateway/never-made/")),
        ),
        (
            "the ARN of a gateway this account deleted".to_string(),
            retired.to_string(),
            GATEWAY_NOT_FOUND,
            gateway_not_found(retired),
        ),
    ]
}

/// What else an update asks for, beside the gateway it names: every member the request takes,
/// each on its own, so the refusal is shown to be the LOOKUP's rather than any member's.
///
/// `propagateTags` carries each of the two values the model publishes for it
/// (`smithy_query(query="shape",shape="PropagateGatewayTags")` gives `GATEWAY NONE`), so a value
/// the enum admits is shown to be accepted and then to find no gateway to apply it to.
fn requests() -> Vec<(&'static str, Value)> {
    vec![
        ("asking for nothing else", json!({})),
        (
            "naming the infrastructure role",
            json!({ "infrastructureRoleArn": infrastructure_role() }),
        ),
        (
            "naming a configuration",
            json!({ "configuration": { "hostSharedAlb": { "httpDesync": "defensive" } } }),
        ),
        (
            "propagating the gateway's tags",
            json!({ "propagateTags": "GATEWAY" }),
        ),
        (
            "propagating no tags",
            json!({ "propagateTags": "NONE" }),
        ),
        (
            "turning deletion protection on",
            json!({ "deletionProtection": true }),
        ),
    ]
}

#[tokio::test]
async fn an_update_of_a_gateway_that_is_not_there_is_refused_by_what_it_left_to_resolve() {
    let case = "a gateway the update cannot resolve";
    let router = service();
    let held = create_gateway(&router, HELD, case).await;
    let retired = create_gateway(&router, RETIRED, case).await;
    ok(
        &router,
        "DeleteGateway",
        json!({ "gateway": RETIRED }),
        case,
    )
    .await;

    for (row, reference, code_expected, message_expected) in unresolved(&held, &retired) {
        // Each reference is sent with every shape of update the operation takes: the gateway the
        // reference resolves is what refuses, so what else the request asks for cannot change
        // the answer — including a `propagateTags` the enum publishes, which is accepted as a
        // value and then has no gateway to be applied to.
        for (asking, extra) in requests() {
            let row = format!("{row}, {asking}");
            let mut request = json!({ "gateway": reference });
            with_members(&mut request, extra);
            let (code, message) = refusal(&router, "UpdateGateway", request, &row).await;
            assert_eq!(
                (code.as_str(), message.as_str()),
                (code_expected, message_expected.as_str()),
                "case {row:?}: expected the update of {reference:?} to be refused as \
                 {code_expected} with {message_expected:?}, got {code} with {message:?}"
            );
        }
    }

    // The READ answers the conflated refusal for a reference of EITHER kind, while the
    // delete splits them the way the update does: which class an operation answers an absence
    // with is recorded per operation rather than being one class for the whole surface.
    for (operation, reference, code_expected, message_expected) in [
        (
            "DescribeGateway",
            "never-made",
            ACCESS_DENIED,
            REFERENCE_DENIED.to_string(),
        ),
        (
            "DescribeGateway",
            RETIRED,
            ACCESS_DENIED,
            REFERENCE_DENIED.to_string(),
        ),
        (
            "DeleteGateway",
            "never-made",
            ACCESS_DENIED,
            REFERENCE_DENIED.to_string(),
        ),
        (
            "DeleteGateway",
            RETIRED,
            GATEWAY_NOT_FOUND,
            gateway_not_found(RETIRED),
        ),
    ] {
        let row = format!("{operation} of {reference:?}");
        let (code, message) = refusal(
            &router,
            operation,
            json!({ "gateway": reference }),
            &row,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (code_expected, message_expected.as_str()),
            "case {row:?}: expected {operation} of {reference:?} to answer {code_expected} with \
             {message_expected:?}, got {code} with {message:?}"
        );
    }

    // Nothing the refused updates named was created, and the gateway the account DOES hold still
    // takes an update: the refusals are about the gateway the reference resolves and not about
    // the request's other members.
    for (row, reference, _code, _message) in unresolved(&held, &retired) {
        let (code, _message) = refusal(
            &router,
            "DescribeGateway",
            json!({ "gateway": reference }),
            &row,
        )
        .await;
        assert_eq!(
            code, ACCESS_DENIED,
            "case {row:?}: expected the refused update to have stored no gateway under \
             {reference:?}, got {code}"
        );
    }
    let answered = ok(
        &router,
        "UpdateGateway",
        json!({
            "gateway": held.clone(),
            "infrastructureRoleArn": infrastructure_role(),
            "configuration": { "hostSharedAlb": { "httpDesync": "strictest" } },
        }),
        case,
    )
    .await;
    assert_eq!(
        string(&answered, "gatewayArn", case),
        held,
        "case {case:?}: expected the held gateway to take the update, got {answered}"
    );

    // And the update it took was applied: the clock owes the terminal status, so this waits for
    // the member the update wrote to be reported rather than for a span.
    let settled = poll_until(
        case,
        "the gateway to report the update",
        || async {
            ok(
                &router,
                "DescribeGateway",
                json!({ "gateway": HELD }),
                case,
            )
            .await
        },
        |body| body["gateway"]["status"] == json!("UPDATE_COMPLETE"),
    )
    .await;
    assert_eq!(
        settled["gateway"]["configuration"]["hostSharedAlb"]["httpDesync"],
        json!("strictest"),
        "case {case:?}: expected the update to have been written, got {settled}"
    );
}
