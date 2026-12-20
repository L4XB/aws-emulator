// SPDX-License-Identifier: CC0-1.0

//! WHICH refusal a `gateway` reference that resolves no gateway of this account earns from the
//! calls that act on ONE gateway's record, driven end to end over the shared wire harness in
//! [`crate::ecs_wire`].
//!
//! The rule under test: what the reference left Amazon ECS to RESOLVE decides the refusal. A
//! COMPLETE gateway ARN — `arn:<partition>:ecs:<region>:<account>:gateway/<name>/<id>`, which
//! spells the Region, the account, the gateway's name and the id minted with it — identifies ONE
//! gateway resource by itself, whatever the account holds under it, so a reference in that form
//! that resolves nothing is the gateway that is NOT THERE: the `UpdateGateway` and
//! `DeleteGateway` of such a reference answer the class the model declares for that condition
//! (`smithy_query(query="operation",operation="UpdateGateway,DeleteGateway")` binds
//! `GatewayNotFoundException`, a client error at HTTP 400: "The specified gateway wasn't found.
//! Check that the gateway name or ARN is correct and that the gateway exists in your account and
//! Region"), worded with the one sentence this surface states that class with — fixed text with
//! the reference the request carried after it. So does either form of a gateway this account HELD
//! and has deleted: "After you delete a gateway, subsequent requests for it return a
//! GatewayNotFoundException."
//!
//! A NAME this account merely holds no gateway under names a gateway only once Amazon ECS has
//! resolved it among the gateways the caller may SEE, and that miss is not disclosed: it earns
//! the one sentence this surface publishes for a gateway it will not act on, conflating "you may
//! not" with "there is none" so a caller cannot probe for gateways it cannot see by spelling
//! names.
//!
//! The rows span the FORM and shape of a reference that resolves nothing — an ARN whose id is
//! spelled as the hyphenated 36-character identifier this service mints, one whose id is a short
//! identifier, one whose name carries the characters a name is spelled in, one whose name is at
//! the length a name may carry, the ARN and then the name of a gateway this account held and
//! deleted, a name it never held, a name of digits alone and a name at that same length bound —
//! and each row is driven through BOTH calls that act on one gateway's record, crossed, for the
//! update, with what else that request asks for, since the refusal is the LOOKUP's and not any
//! member's. The contrast rows send every one of them through the sibling READ, which answers
//! the conflated refusal whatever form the reference is in.
//!
//! Every case goes through the same front door a client uses, so nothing reaches into the state
//! struct, and the suite closes by showing the refused calls performed nothing.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{gateway_arn_of, ok, refusal, service, string, with_members, ACCOUNT,
    SIGNED_REGION};
use crate::express_gateway_services::infrastructure_role;

/// The gateway this account holds throughout — so every refused row is asked of an account that
/// HOLDS gateways — and the one it creates and deletes, so a reference to a gateway whose
/// lifecycle this account ENDED stands in the table beside references it never minted.
const HELD: &str = "edge";
const RETIRED: &str = "retired";

/// How long a gateway name may be — `CreateGatewayRequest$name`: "The name must be unique within
/// your account and can be up to 255 characters."
const MAX_NAME_LENGTH: usize = 255;

/// The class a reference that identified one gateway resource and resolved nothing earns, and the
/// sentence this surface words it with: fixed text with the reference the request carried.
const GATEWAY_NOT_FOUND: &str = "GatewayNotFoundException";
fn gateway_not_found(reference: &str) -> String {
    format!("Gateway not found: {reference}")
}

/// The refusal a NAME this account holds no gateway under earns: ONE sentence conflating "you may
/// not" with "there is none".
const ACCESS_DENIED: &str = "AccessDeniedException";
const REFERENCE_DENIED: &str = "You are not authorized to perform this operation on the \
                                specified gateway, or it does not exist.";

/// An id of the shape this service mints a gateway's own id in — the hyphenated 36-character
/// identifier — belonging to no gateway of this account.
const UNMINTED_ID: &str = "0c0782db-9f2b-4f8e-9a31-5c0a7d2e1b64";

/// A gateway ARN of this account and Region naming `name` and `id`, built the way the create
/// answers one ([`crate::ecs_wire::gateway_arn_of`] reads the same form off a create), so a row
/// can address a gateway resource this account never minted.
fn gateway_arn(name: &str, id: &str) -> String {
    format!("arn:aws:ecs:{SIGNED_REGION}:{ACCOUNT}:gateway/{name}/{id}")
}

/// Create one gateway with deletion protection off — so it can be deleted, and so a refused call
/// is the identifier's doing rather than a setting of the gateway's — and answer its ARN.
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
/// sentence what that reference left to resolve earns it.
fn unresolved(retired_arn: &str) -> Vec<(String, String, &'static str, String)> {
    // `RESOURCE_NAME_PATTERN`: letters, numbers, underscores and hyphens, up to 255 characters —
    // so a name of exactly that length is a name this account could hold a gateway under.
    let longest = "g".repeat(MAX_NAME_LENGTH);
    let reported = |reference: String| {
        let message = gateway_not_found(&reference);
        (reference, GATEWAY_NOT_FOUND, message)
    };
    let denied = |reference: String| (reference, ACCESS_DENIED, REFERENCE_DENIED.to_string());
    vec![
        (
            "an ARN naming a gateway id of the shape this service mints".to_string(),
            reported(gateway_arn("never-made", UNMINTED_ID)),
        ),
        (
            "an ARN whose id is spelled as a short identifier".to_string(),
            reported(gateway_arn("never-made", "00000001")),
        ),
        (
            "an ARN whose name carries the characters a name is spelled in".to_string(),
            reported(gateway_arn("store_front-1", UNMINTED_ID)),
        ),
        (
            "an ARN whose name is at the length a name may carry".to_string(),
            reported(gateway_arn(&longest, UNMINTED_ID)),
        ),
        (
            "the ARN of a gateway this account held and deleted".to_string(),
            reported(retired_arn.to_string()),
        ),
        (
            "the name of a gateway this account held and deleted".to_string(),
            reported(RETIRED.to_string()),
        ),
        (
            "a name this account never held".to_string(),
            denied("never-made".to_string()),
        ),
        (
            "a name of digits alone this account never held".to_string(),
            denied("20261218".to_string()),
        ),
        (
            "a name at the length a name may carry".to_string(),
            denied(longest),
        ),
    ]
    .into_iter()
    .map(|(row, (reference, code, message))| (row, reference, code, message))
    .collect()
}

/// What else an update asks for beside the gateway it names: the members the operation takes, so
/// the refusal is shown to be the LOOKUP's rather than any member's. `propagateTags` carries each
/// value its enum publishes (`smithy_query(query="shape",shape="PropagateGatewayTags")` gives
/// `GATEWAY NONE`), so a value the enum admits is accepted and then finds no gateway to apply to.
fn updates() -> Vec<(&'static str, Value)> {
    vec![
        (
            "propagating the gateway's tags",
            json!({
                "infrastructureRoleArn": infrastructure_role(),
                "configuration": { "hostSharedAlb": { "httpDesync": "defensive" } },
                "propagateTags": "GATEWAY",
            }),
        ),
        (
            "propagating no tags",
            json!({
                "infrastructureRoleArn": infrastructure_role(),
                "configuration": { "hostSharedAlb": { "httpDesync": "defensive" } },
                "propagateTags": "NONE",
            }),
        ),
        (
            "naming a configuration alone",
            json!({ "configuration": { "hostSharedAlb": { "httpDesync": "strictest" } } }),
        ),
        (
            "turning deletion protection on",
            json!({ "deletionProtection": true }),
        ),
    ]
}

#[tokio::test]
async fn a_reference_that_names_one_gateway_resource_is_refused_as_the_gateway_that_is_not_there()
{
    let case = "a gateway no call can resolve";
    let router = service();
    let held = create_gateway(&router, HELD, case).await;
    let retired = create_gateway(&router, RETIRED, case).await;
    ok(&router, "DeleteGateway", json!({ "gateway": RETIRED }), case).await;

    for (row, reference, code_expected, message_expected) in unresolved(&retired) {
        // The UPDATE, with every shape of update the operation takes: what else the request asks
        // for cannot change which refusal the reference earns.
        for (asking, extra) in updates() {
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

        // And the DELETE, the other call that acts on one gateway's record, which tells the two
        // apart exactly as the update does.
        let (code, message) = refusal(
            &router,
            "DeleteGateway",
            json!({ "gateway": reference }),
            &row,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (code_expected, message_expected.as_str()),
            "case {row:?}: expected the delete of {reference:?} to be refused as {code_expected} \
             with {message_expected:?}, got {code} with {message:?}"
        );

        // The sibling READ answers the conflated refusal for a reference in EITHER form: which
        // class an operation states an absence in is that operation's own.
        let (code, message) = refusal(
            &router,
            "DescribeGateway",
            json!({ "gateway": reference }),
            &row,
        )
        .await;
        assert_eq!(
            (code.as_str(), message.as_str()),
            (ACCESS_DENIED, REFERENCE_DENIED),
            "case {row:?}: expected the read of {reference:?} to answer the conflated refusal, \
             got {code} with {message:?}"
        );
    }

    // Nothing any refused call named came to exist, nothing it addressed was removed, and the
    // gateway this account DOES hold still stands and still takes an update.
    let standing = ok(
        &router,
        "DescribeGateway",
        json!({ "gateway": HELD }),
        case,
    )
    .await;
    assert_eq!(
        string(&standing["gateway"], "gatewayArn", case),
        held,
        "case {case:?}: expected the gateway the account holds to stand, got {standing}"
    );
    let answered = ok(
        &router,
        "UpdateGateway",
        json!({
            "gateway": held.clone(),
            "propagateTags": "GATEWAY",
        }),
        case,
    )
    .await;
    assert_eq!(
        string(&answered, "gatewayArn", case),
        held,
        "case {case:?}: expected the held gateway to take the update, got {answered}"
    );
}
