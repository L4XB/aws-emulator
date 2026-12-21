// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the integration QUICK CREATE builds from an api's `Target`: the
//! type, the method and the payload format version it carries.
//!
//! Every test drives the real `restJson1` request path — `MultiServiceRouter::dispatch` over a
//! signed `http::Request` — so what is asserted is the wire behaviour a client sees.
//!
//! The rule, one level above the recorded request (an `UpdateApi(Target=<function ARN>)` over
//! an api quick-created against a URL):
//!
//! > **A quick-create `Target` decides the integration's type, the method it calls its backend
//! > with and its payload format version together.** "For HTTP integrations, specify a fully
//! > qualified URL. For Lambda integrations, specify a function ARN. The type of the
//! > integration will be HTTP_PROXY or AWS_PROXY, respectively"
//! > (`smithy_query(query="doc",shape="CreateApiRequest",member="Target")`). A Lambda proxy
//! > integration is invoked through Lambda's own Invoke action, which is served for `POST`
//! > alone, and carries the later of the two payload formats the member documents
//! > (`Integration$PayloadFormatVersion`: "Supported values for Lambda proxy integrations are
//! > 1.0 and 2.0"); an HTTP upstream is reached through the catch-all route quick create wires
//! > to the integration, which forwards whatever method the call arrived with — every method,
//! > which is what an `IntegrationMethod` of `ANY` names — at the one payload format every
//! > other integration supports. The two writers of that integration answer alike: `CreateApi`
//! > builds it and `UpdateApi$Target` moves it ("The value provided updates the integration URI
//! > and integration type").
//!
//! The rows span what the rule generalises over: the form of the target (a bare function ARN,
//! one carrying a version qualifier, one carrying an alias, an `https` URL, an `http` URL, a
//! URL with no path), and which writer put it there — the create, and a patch in either
//! direction between the two forms.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{as_str, call, emulator};

/// What a target of one form makes of the integration: its `IntegrationType`, the
/// `IntegrationMethod` it calls its backend with, and its `PayloadFormatVersion`.
#[derive(Debug, PartialEq, Eq)]
struct Shape {
    integration_type: &'static str,
    integration_method: &'static str,
    payload_format_version: &'static str,
}

/// The integration a target naming a Lambda FUNCTION builds.
const FUNCTION: Shape = Shape {
    integration_type: "AWS_PROXY",
    integration_method: "POST",
    payload_format_version: "2.0",
};

/// The integration a target naming an HTTP UPSTREAM builds.
const UPSTREAM: Shape = Shape {
    integration_type: "HTTP_PROXY",
    integration_method: "ANY",
    payload_format_version: "1.0",
};

/// Every target form, with the integration it builds.
fn targets() -> Vec<(&'static str, &'static str, Shape)> {
    vec![
        (
            "a bare function ARN",
            "arn:aws:lambda:eu-west-1:000000000000:function:handler",
            FUNCTION,
        ),
        (
            "a function ARN with a version qualifier",
            "arn:aws:lambda:eu-west-1:000000000000:function:handler:7",
            FUNCTION,
        ),
        (
            "a function ARN with an alias qualifier",
            "arn:aws:lambda:eu-west-1:000000000000:function:handler:live",
            FUNCTION,
        ),
        (
            "an https url with a path",
            "https://orders.example.com/orders",
            UPSTREAM,
        ),
        ("an http url", "http://orders.example.com/v1", UPSTREAM),
        (
            "an https url with no path",
            "https://orders.example.com",
            UPSTREAM,
        ),
    ]
}

/// The one integration `api_id` holds, read back through `GetIntegrations`.
async fn the_integration(emulator: &MultiServiceRouter, case: &str, api_id: &str) -> Value {
    let (status, listed) = call(
        emulator,
        "GET",
        &format!("/v2/apis/{api_id}/integrations"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from GetIntegrations, got {status} {listed}"
    );
    let items = listed["items"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        items.len(),
        1,
        "case {case:?}: quick create mints exactly one integration, got {listed}"
    );
    items[0].clone()
}

/// The three members of `integration` the rule decides.
fn shape_of(integration: &Value) -> (String, String, String) {
    (
        as_str(integration, "integrationType"),
        as_str(integration, "integrationMethod"),
        as_str(integration, "payloadFormatVersion"),
    )
}

/// `shape` as the triple a read reports.
fn expected(shape: &Shape) -> (String, String, String) {
    (
        shape.integration_type.to_string(),
        shape.integration_method.to_string(),
        shape.payload_format_version.to_string(),
    )
}

#[tokio::test]
async fn the_integration_quick_create_mints_is_shaped_by_the_targets_form() {
    let emulator = emulator();

    for (index, (case, target, shape)) in targets().into_iter().enumerate() {
        let (status, created) = call(
            &emulator,
            "POST",
            "/v2/apis",
            Some(json!({
                "name": format!("quick-create-shape-{index}"),
                "protocolType": "HTTP",
                "target": target
            })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from CreateApi, got {status} {created}"
        );
        let api_id = as_str(&created, "apiId");

        let integration = the_integration(&emulator, case, &api_id).await;
        assert_eq!(
            shape_of(&integration),
            expected(&shape),
            "case {case:?} ({target:?}): expected the integration quick create minted to be \
             shaped by the target's form, got {integration}"
        );
        assert_eq!(
            as_str(&integration, "integrationUri"),
            target,
            "case {case:?}: the integration must carry the Target as its uri, got {integration}"
        );
    }
}

#[tokio::test]
async fn a_patched_target_reshapes_the_managed_integration_the_same_way() {
    let emulator = emulator();

    // Each target form is patched over an api quick-created against the OTHER form, so every
    // row moves the integration across the two types.
    let other = "https://seed.example.com/seed";
    let seed_function = "arn:aws:lambda:eu-west-1:000000000000:function:seed";

    for (index, (case, target, shape)) in targets().into_iter().enumerate() {
        let created_target = if shape == FUNCTION {
            other
        } else {
            seed_function
        };
        let (status, created) = call(
            &emulator,
            "POST",
            "/v2/apis",
            Some(json!({
                "name": format!("quick-create-reshape-{index}"),
                "protocolType": "HTTP",
                "target": created_target
            })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from CreateApi, got {status} {created}"
        );
        let api_id = as_str(&created, "apiId");

        let (status, patched) = call(
            &emulator,
            "PATCH",
            &format!("/v2/apis/{api_id}"),
            Some(json!({ "target": target })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected the patch to be taken, got {status} {patched}"
        );

        let integration = the_integration(&emulator, case, &api_id).await;
        assert_eq!(
            shape_of(&integration),
            expected(&shape),
            "case {case:?} ({target:?}): expected the patched integration to be shaped by the \
             new target's form, got {integration}"
        );
        assert_eq!(
            as_str(&integration, "integrationUri"),
            target,
            "case {case:?}: the patched integration must carry the new Target, got {integration}"
        );
    }
}
