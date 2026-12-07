// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the identifier an integration-addressed call reports once the
//! method that carried the integration is GONE — the state `DeleteMethod` leaves behind,
//! because deleting a method removes the integration it carried with it.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees, not what a handler returns. The emulator, the request builder, the
//! `CreateRestApi` / `CreateResource` / `PutMethod` / `PutIntegration` /
//! `PutIntegrationResponse` helpers and the refusal assertion are this crate's existing
//! harness, reused from `rest_api_lifecycle`, `method_integration`, `integration_response`
//! and `base_path_mapping`.
//!
//! THE RULE UNDER TEST: a `NotFoundException` names the identifier the call had to
//! RESOLVE. An `Integration` carries no identifier of its own — it is the ONE record a
//! resource holds under the verb in the URI — so every address no integration stands at is
//! the same unresolvable integration, whether the verb never named a method, the method
//! was removed, or the method stands with an empty slot: each call that needs that record
//! to be there is refused with the integration's own sentence. The method's own sentence
//! answers the calls whose target IS the method and the two that write its integration
//! slot; a `statusCode` the caller names and the integration holds no response under is
//! reported as the status code, because that half of the address is the caller's key.
//!
//! The tables span what the rule generalises over: the condition that leaves the address
//! unresolvable (never created, removed with its method, an empty slot), every operation
//! that needs the integration record, the verb the method is addressed by, and the status
//! codes an integration response is keyed by.

use serde_json::{json, Value};

use crate::base_path_mapping::assert_refusal;
use crate::integration_response::{get_integration_response, put_integration_response};
use crate::method_integration::{
    get_integration, get_method, put_integration, put_method, resource_with_a_method,
};
use crate::rest_api_lifecycle::{create_api, Answer, Gateway};

/// The sentence an address no integration stands at earns, spelled out here rather than
/// imported from the crate so a change of wording is caught rather than followed. Source:
/// API Gateway's recorded refusals of `GetIntegration` after a `DeleteMethod` and of
/// `GetIntegration` / `GetIntegrationResponse` on a resource whose addressed method was
/// never created.
const NO_SUCH_INTEGRATION: &str = "Invalid Integration identifier specified";

/// The sentence an unresolvable METHOD identifier earns; see [`NO_SUCH_INTEGRATION`].
/// Source: API Gateway's recorded refusal of a `PutIntegration` on a resource with no
/// method under the addressed verb.
const NO_SUCH_METHOD: &str = "Invalid Method identifier specified";

/// The sentence a `statusCode` naming no response of the addressed integration earns; see
/// [`NO_SUCH_INTEGRATION`]. Source: API Gateway's recorded refusal of a
/// `GetIntegrationResponse` on an integration that stands and holds no response under the
/// requested code.
const NO_SUCH_RESPONSE_CODE: &str = "Invalid Response status code specified";

/// The modelled failure every row is answered with.
const NOT_FOUND: (u16, &str) = (404, "NotFoundException");

/// The status code the integrations below carry a response under.
const STORED_CODE: &str = "200";

/// `DeleteMethod` for `verb` on `resource` of `api`.
async fn delete_method(gateway: &Gateway, api: &str, resource: &str, verb: &str) -> Answer {
    gateway
        .call(
            "DELETE",
            &format!("/restapis/{api}/resources/{resource}/methods/{verb}"),
            None,
        )
        .await
}

/// One call below a method's integration: the operation, its HTTP method, the part of the
/// URI below the verb, and the request body it carries.
type AddressedCall<'a> = (&'a str, &'a str, &'a str, Option<Value>);

/// Every call that needs the integration record to BE THERE, as
/// `integration_address_refusals` tables them: the integration's own read and patch, and
/// all four calls on one of its integration responses.
fn calls_needing_the_integration() -> Vec<AddressedCall<'static>> {
    vec![
        ("GetIntegration", "GET", "/integration", None),
        (
            "UpdateIntegration",
            "PATCH",
            "/integration",
            Some(json!({ "patchOperations": [] })),
        ),
        (
            "GetIntegrationResponse",
            "GET",
            "/integration/responses/200",
            None,
        ),
        (
            "PutIntegrationResponse",
            "PUT",
            "/integration/responses/200",
            Some(json!({})),
        ),
        (
            "UpdateIntegrationResponse",
            "PATCH",
            "/integration/responses/200",
            Some(json!({ "patchOperations": [] })),
        ),
        (
            "DeleteIntegrationResponse",
            "DELETE",
            "/integration/responses/200",
            None,
        ),
    ]
}

/// A resource of `api` under `root` carrying a `verb` method with a MOCK integration and
/// one integration response under [`STORED_CODE`], answering its resource id.
async fn wired_resource(gateway: &Gateway, api: &str, root: &str, part: &str, verb: &str) -> String {
    let resource = resource_with_a_method(gateway, api, root, part, verb, json!({})).await;
    let created = put_integration(gateway, api, &resource, verb, json!({ "type": "MOCK" })).await;
    assert_eq!(
        created.status, 201,
        "case PutIntegration({part}/{verb}): expected 201, got {} with {:?}",
        created.status, created.body
    );
    let response =
        put_integration_response(gateway, api, &resource, verb, STORED_CODE, json!({})).await;
    assert_eq!(
        response.status, 201,
        "case PutIntegrationResponse({part}/{verb}/{STORED_CODE}): expected 201, got {} with {:?}",
        response.status, response.body
    );
    resource
}

#[tokio::test]
async fn a_method_removed_with_its_integration_leaves_the_integration_unresolvable() {
    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "integration-after-method-removal").await;

    // Rows differ in the verb the removed method was addressed by, so the refusal is shown
    // to be the integration identifier's and not one verb's.
    for verb in ["GET", "POST", "ANY"] {
        let resource = wired_resource(&gateway, &api, &root, &format!("pets-{verb}"), verb).await;
        // The integration stands before the removal, which is what makes the rows below
        // about the removal rather than about a method that never carried one.
        let before = get_integration(&gateway, &api, &resource, verb).await;
        assert_eq!(
            before.status, 200,
            "case GetIntegration({verb}) before the removal: expected 200, got {} with {:?}",
            before.status, before.body
        );

        let removed = delete_method(&gateway, &api, &resource, verb).await;
        assert_eq!(
            removed.status, 204,
            "case DeleteMethod({verb}): expected the modelled 204, got {} with {:?}",
            removed.status, removed.body
        );

        for (operation, http_method, suffix, body) in calls_needing_the_integration() {
            let case = format!("{operation} on the {verb} method removed with its integration");
            let answer = gateway
                .call(
                    http_method,
                    &format!("/restapis/{api}/resources/{resource}/methods/{verb}{suffix}"),
                    body,
                )
                .await;
            assert_refusal(&answer, NOT_FOUND, NO_SUCH_INTEGRATION, &case);
        }

        // The contrasting classes of call: the one whose own target IS the method, and the
        // two that WRITE the method's integration slot, report the method that is gone.
        let case = format!("GetMethod on the removed {verb} method");
        assert_refusal(
            &get_method(&gateway, &api, &resource, verb).await,
            NOT_FOUND,
            NO_SUCH_METHOD,
            &case,
        );
        let case = format!("PutIntegration on the removed {verb} method");
        assert_refusal(
            &put_integration(&gateway, &api, &resource, verb, json!({ "type": "MOCK" })).await,
            NOT_FOUND,
            NO_SUCH_METHOD,
            &case,
        );
        let case = format!("DeleteIntegration on the removed {verb} method");
        assert_refusal(
            &gateway
                .call(
                    "DELETE",
                    &format!("/restapis/{api}/resources/{resource}/methods/{verb}/integration"),
                    None,
                )
                .await,
            NOT_FOUND,
            NO_SUCH_METHOD,
            &case,
        );
    }
}

#[tokio::test]
async fn one_sentence_answers_every_address_no_integration_stands_at() {
    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "integration-address-conditions").await;

    // The three conditions that leave an integration's address unresolvable, each as the
    // (resource, verb) pair that addresses it: a method that was never created, a method
    // removed with its integration, and a method standing with an empty slot.
    let wired = wired_resource(&gateway, &api, &root, "wired", "GET").await;
    let removed = wired_resource(&gateway, &api, &root, "removed", "POST").await;
    let gone = delete_method(&gateway, &api, &removed, "POST").await;
    assert_eq!(
        gone.status, 204,
        "case DeleteMethod(removed/POST): expected the modelled 204, got {} with {:?}",
        gone.status, gone.body
    );
    let bare = resource_with_a_method(&gateway, &api, &root, "bare", "DELETE", json!({})).await;

    let conditions: Vec<(&str, &str, &str)> = vec![
        ("a verb no method was ever put on", wired.as_str(), "PUT"),
        ("a method removed with its integration", removed.as_str(), "POST"),
        ("a method standing with an empty slot", bare.as_str(), "DELETE"),
    ];

    let mut sentences: Vec<String> = Vec::new();
    for (condition, resource, verb) in &conditions {
        for (operation, http_method, suffix, body) in calls_needing_the_integration() {
            let case = format!("{operation} on {condition}");
            let answer = gateway
                .call(
                    http_method,
                    &format!("/restapis/{api}/resources/{resource}/methods/{verb}{suffix}"),
                    body,
                )
                .await;
            assert_refusal(&answer, NOT_FOUND, NO_SUCH_INTEGRATION, &case);
            sentences.push(
                answer.body["message"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case}: expected a message, got {:?}", answer.body)
                    })
                    .to_string(),
            );
        }
    }
    sentences.dedup();
    assert_eq!(
        sentences.len(),
        1,
        "case every unresolvable integration address: expected one sentence for all of \
         them, got {sentences:?}"
    );
}

#[tokio::test]
async fn an_integration_that_stands_reports_the_status_code_the_caller_named() {
    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "integration-response-code-half").await;
    let resource = wired_resource(&gateway, &api, &root, "pets", "GET").await;

    // The stored code resolves...
    let stored = get_integration_response(&gateway, &api, &resource, "GET", STORED_CODE).await;
    assert_eq!(
        stored.status, 200,
        "case GetIntegrationResponse({STORED_CODE}): expected 200, got {} with {:?}",
        stored.status, stored.body
    );
    // ... and a code the integration holds no response under is the CALLER's key failing,
    // not the integration's: rows differ in the code, over the classes a status code
    // takes (success, redirection, client error, server error).
    for code in ["201", "302", "404", "500"] {
        let case = format!("GetIntegrationResponse({code}) on an integration that stands");
        assert_refusal(
            &get_integration_response(&gateway, &api, &resource, "GET", code).await,
            NOT_FOUND,
            NO_SUCH_RESPONSE_CODE,
            &case,
        );
    }

    // Removing the method takes the integration with it, so the SAME codes then report the
    // integration rather than the code: the integration's address fails first.
    let removed = delete_method(&gateway, &api, &resource, "GET").await;
    assert_eq!(
        removed.status, 204,
        "case DeleteMethod(GET): expected the modelled 204, got {} with {:?}",
        removed.status, removed.body
    );
    for code in [STORED_CODE, "201", "302", "404", "500"] {
        let case = format!("GetIntegrationResponse({code}) after the method was removed");
        assert_refusal(
            &get_integration_response(&gateway, &api, &resource, "GET", code).await,
            NOT_FOUND,
            NO_SUCH_INTEGRATION,
            &case,
        );
    }

    // And the method can be stood up again, which makes the integration creatable and the
    // codes resolvable once more: the refusals above reported state, not a latch.
    put_method(&gateway, &api, &resource, "GET").await;
    let created = put_integration(&gateway, &api, &resource, "GET", json!({ "type": "MOCK" })).await;
    assert_eq!(
        created.status, 201,
        "case PutIntegration after the method was recreated: expected 201, got {} with {:?}",
        created.status, created.body
    );
    let case = "GetIntegrationResponse(200) on the recreated integration".to_string();
    assert_refusal(
        &get_integration_response(&gateway, &api, &resource, "GET", STORED_CODE).await,
        NOT_FOUND,
        NO_SUCH_RESPONSE_CODE,
        &case,
    );
}
