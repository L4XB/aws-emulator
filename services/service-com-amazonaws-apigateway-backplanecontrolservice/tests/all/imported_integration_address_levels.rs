// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH link of an integration's address an IMPORTED API reports as
//! unresolvable — the shape a client meets after provisioning an API from an OpenAPI
//! document, where the methods and integrations it then reads back were created by the
//! import rather than by `PutMethod` / `PutIntegration`.
//!
//! Every case drives the real wire path — `POST /restapis?mode=import` and the integration
//! reads below it, as `restJson1` HTTP requests through the multi-service router into the
//! mounted service — so what is asserted is what a client sees, not what a handler returns.
//! The emulator, the import helper, the resource lookup, the per-call table and the refusal
//! assertion are this crate's existing harness, reused from `rest_api_create_from_import`,
//! `rest_api_import_integrations`, `integration_address_refusals`, `method_integration` and
//! `base_path_mapping`.
//!
//! THE RULE UNDER TEST: a `NotFoundException` names the record the CALL has to find
//! already standing. A call addressed at a method's integration, or at one of that
//! integration's responses, has to find the INTEGRATION, so it reports the integration
//! whichever way none stands at the addressed verb — the document left the resource with no
//! method at all, it declares no operation under that verb, or it declared the method with
//! no integration extension — while the calls that write the method's integration slot
//! themselves, and the calls whose own target IS the method, report the METHOD.
//!
//! The rows span what the rule generalises over: the condition that leaves no integration
//! standing (a resource the document left with no method at all, a verb the document does
//! not declare on a resource that carries another, a method declared with no integration
//! extension), the resource the address lands on (the root, a greedy proxy route, a plain
//! path), the verb it is addressed by, and every operation whose URI carries the verb below
//! the integration.

use serde_json::json;

use crate::base_path_mapping::assert_refusal;
use crate::integration_address_refusals::calls_needing_the_integration;
use crate::method_integration::{get_integration, get_method, put_integration};
use crate::rest_api_create_from_import::import_created;
use crate::rest_api_import_integrations::resource_at;
use crate::rest_api_lifecycle::{string_member, Gateway};

/// The sentence a call that has to find the METHOD earns when the addressed verb names
/// none, spelled out here rather than imported from the crate so a change of wording is
/// caught rather than followed. Source: API Gateway's recorded refusal of a
/// `PutIntegration` addressed at a verb no method of the resource stands under.
const NO_SUCH_METHOD: &str = "Invalid Method identifier specified";

/// The sentence a call that has to find an INTEGRATION earns when none stands at the
/// addressed verb; see [`NO_SUCH_METHOD`]. Source: API Gateway's recorded refusals of
/// `GetIntegration` on a method whose integration had been deleted and on a resource that
/// carries no method under the addressed verb.
const NO_SUCH_INTEGRATION: &str = "Invalid Integration identifier specified";

/// The modelled failure every row is answered with.
const NOT_FOUND: (u16, &str) = (404, "NotFoundException");

/// A document declaring a greedy proxy route with an `ANY` method carrying an integration,
/// and a plain path whose operation declares NO integration extension — the two states an
/// import leaves a method in.
fn definition() -> String {
    json!({
        "openapi": "3.0.1",
        "info": { "title": "greedy-proxy-address" },
        "paths": {
            "/{proxy+}": {
                "x-amazon-apigateway-any-method": {
                    "responses": { "200": { "description": "ok" } },
                    "x-amazon-apigateway-integration": {
                        "type": "http_proxy",
                        "httpMethod": "any",
                        "uri": "https://backend.example.com/{proxy}"
                    }
                }
            },
            "/pets": {
                "get": { "responses": { "200": { "description": "ok" } } }
            }
        }
    })
    .to_string()
}

#[tokio::test]
async fn an_imported_api_reports_the_record_each_integration_call_has_to_find() {
    let case = "an imported greedy proxy document";
    let gateway = Gateway::new();
    let created = import_created(&gateway, case, &definition()).await;
    let api = string_member(&created, "id", case);

    // What the import left behind: the greedy route's ANY method carries the declared
    // integration, so the address below it RESOLVES — the refusals below are about the
    // addresses it did not create, not about an import that created nothing.
    let proxy = resource_at(&gateway, &api, "/{proxy+}", case).await;
    let wired = get_integration(&gateway, &api, &proxy, "ANY").await;
    assert_eq!(
        wired.status, 200,
        "case {case}: GetIntegration for the imported ANY method expected 200, got {} with {:?}",
        wired.status, wired.body
    );
    assert_eq!(
        wired.body["type"].as_str(),
        Some("HTTP_PROXY"),
        "case {case}: expected the declared integration type, got {:?}",
        wired.body["type"]
    );

    // The method the document declared with no integration extension stands: its own read
    // is served, so the integration is the only link of its address that is unresolvable.
    let pets = resource_at(&gateway, &api, "/pets", case).await;
    let standing = get_method(&gateway, &api, &pets, "GET").await;
    assert_eq!(
        standing.status, 200,
        "case {case}: GetMethod for the imported GET method expected 200, got {} with {:?}",
        standing.status, standing.body
    );

    // The root resource an import of a greedy route leaves with no method at all, so every
    // verb addressed on it names no method.
    let root = resource_at(&gateway, &api, "/", case).await;

    // One row per address that carries no standing integration: the resource it lands on,
    // the verb it carries and the record the call reports.
    let rows: Vec<(&str, &str, &str, &str)> = vec![
        (
            "the root resource, which the greedy route left with no method",
            root.as_str(),
            "ANY",
            NO_SUCH_INTEGRATION,
        ),
        (
            "the root resource addressed by a verb of the catalog",
            root.as_str(),
            "GET",
            NO_SUCH_INTEGRATION,
        ),
        (
            "a verb the greedy route does not declare on its own resource",
            proxy.as_str(),
            "POST",
            NO_SUCH_INTEGRATION,
        ),
        (
            "a verb no operation of the document declares on the plain path",
            pets.as_str(),
            "DELETE",
            NO_SUCH_INTEGRATION,
        ),
        (
            "the imported method that declares no integration extension",
            pets.as_str(),
            "GET",
            NO_SUCH_INTEGRATION,
        ),
    ];

    for (condition, resource, verb, message) in &rows {
        // Every operation that reaches for the integration states the SAME sentence for one
        // condition: what it reports is the record it has to find, not what the URI
        // addresses under it.
        for (operation, http_method, suffix, body) in calls_needing_the_integration() {
            let case = format!("{operation} on {condition}");
            let answer = gateway
                .call(
                    http_method,
                    &format!("/restapis/{api}/resources/{resource}/methods/{verb}{suffix}"),
                    body,
                )
                .await;
            assert_refusal(&answer, NOT_FOUND, message, &case);
        }
    }

    // The contrast a client branches on: the calls that have to find the METHOD say so for
    // the same address an integration read reports the integration for.
    let absent_method = get_integration(&gateway, &api, &root, "ANY").await;
    let attached = put_integration(&gateway, &api, &root, "ANY", json!({ "type": "MOCK" })).await;
    assert_refusal(
        &attached,
        NOT_FOUND,
        NO_SUCH_METHOD,
        "PutIntegration on the root resource the greedy route left with no method",
    );
    assert_ne!(
        attached.body["message"], absent_method.body["message"],
        "case the imported API's method-less address over both classes of call: expected a \
         sentence each, got {:?} for both",
        attached.body["message"]
    );
    assert_refusal(
        &get_method(&gateway, &api, &root, "ANY").await,
        NOT_FOUND,
        NO_SUCH_METHOD,
        "GetMethod on the root resource the greedy route left with no method",
    );
}
