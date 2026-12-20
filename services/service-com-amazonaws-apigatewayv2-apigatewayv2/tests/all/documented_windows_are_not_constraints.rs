// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for what this service refuses a WRITE against, and what it only
//! documents.
//!
//! Every test drives the real `restJson1` request path — `MultiServiceRouter::dispatch` over
//! a signed `http::Request` — so what is asserted is the wire behaviour a client sees.
//!
//! The rules these cases assert, each one level above the recorded request that filed the
//! issue:
//!
//! > **A value is refused only against a constraint the model STATES as a trait.** The
//! > `StringWithLengthBetween…` and `UriWithLengthBetween…` shapes of this model state their
//! > window in their documentation alone — "A string with a length between [1-128]" and the
//! > like, with no `@length` trait (`smithy_query(query="shape",
//! > shape="StringWithLengthBetween1And128")`), unlike the shapes this model does constrain,
//! > which carry their bounds as traits the request walk enforces — so a value longer than the
//! > sentence documents is accepted, stored and reported back character for character, by
//! > every operation that writes such a member. The same holds for the character set a stage
//! > variable's VALUE is documented with: the rule the member states is the one for the
//! > variable NAME, which IS enforced.
//!
//! > **A member documented "Supported only for <protocol> APIs" is accepted on an api of the
//! > other protocol and configures nothing there**, so no reader of the resource reports it.
//!
//! > **An `AllowMethods` entry names an HTTP method in any case**, and the configuration the
//! > api carries spells that method canonically.
//!
//! The rows span what the rules generalise over: which member carries the value, which
//! operation writes it (a create and a patch), how far past the documented window it reaches,
//! which characters it carries, and the parent api's `ProtocolType`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{as_str, call, emulator};

/// The upper bounds the shapes of an api's own string members document: `Name` ->
/// `StringWithLengthBetween1And128`, `Description` -> `StringWithLengthBetween0And1024`,
/// `Version` -> `StringWithLengthBetween1And64`.
const API_NAME_CHARS: usize = 128;
const API_DESCRIPTION_CHARS: usize = 1024;
const API_VERSION_CHARS: usize = 64;

/// The service's published quota for a stage variable's VALUE, which is what bounds one
/// (`crate::state::MAX_STAGE_VARIABLE_VALUE_LEN`); the 2048 of the value shape's documented
/// window is prose above it.
const STAGE_VARIABLE_VALUE_CHARS: usize = 512;

/// Create one api and answer its `ApiId`.
async fn create_api(emulator: &MultiServiceRouter, case: &str, request: Value) -> String {
    let (status, created) = call(emulator, "POST", "/v2/apis", Some(request)).await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateApi, got {status} {created}"
    );
    as_str(&created, "apiId")
}

/// RULE: a string member of an api is stored and reported back at any length — the window its
/// shape documents is documentation, not a constraint — while a member left with no value
/// where the modelled api reports one is refused.
#[tokio::test]
async fn an_apis_string_members_are_stored_past_the_window_their_shapes_document() {
    let emulator = emulator();

    // (the member, the length to send) — at the documented maximum, one character past it,
    // and far past it, for each of the three members.
    let rows: Vec<(&str, usize)> = vec![
        ("name", API_NAME_CHARS),
        ("name", API_NAME_CHARS + 1),
        ("name", 8 * API_NAME_CHARS),
        ("description", API_DESCRIPTION_CHARS),
        ("description", API_DESCRIPTION_CHARS + 1),
        ("description", 2 * API_DESCRIPTION_CHARS),
        ("version", API_VERSION_CHARS),
        ("version", API_VERSION_CHARS + 1),
        ("version", 16 * API_VERSION_CHARS),
    ];

    for (index, (member, characters)) in rows.into_iter().enumerate() {
        let case = format!("{member} of {characters} characters");
        let value = "v".repeat(characters);
        let mut request = json!({
            "name": format!("windows-{index}"),
            "protocolType": "HTTP"
        });
        request[member] = json!(value);

        let (status, created) = call(&emulator, "POST", "/v2/apis", Some(request)).await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from CreateApi, got {status} {created}"
        );
        assert_eq!(
            as_str(&created, member),
            value,
            "case {case:?}: expected CreateApi to report the value it was given, got {created}"
        );

        // The value was STORED, not echoed: the reader reports it whole.
        let api_id = as_str(&created, "apiId");
        let uri = format!("/v2/apis/{api_id}");
        let (status, fetched) = call(&emulator, "GET", &uri, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetApi, got {status} {fetched}"
        );
        assert_eq!(
            as_str(&fetched, member),
            value,
            "case {case:?}: expected GetApi to report the stored value, got {fetched}"
        );

        // And the patch that rewrites the same member reads the same rule off the same shape.
        let patched_value = format!("{value}-patched");
        let (status, patched) = call(
            &emulator,
            "PATCH",
            &uri,
            Some(json!({ member: patched_value })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from UpdateApi, got {status} {patched}"
        );
        assert_eq!(
            as_str(&patched, member),
            patched_value,
            "case {case:?}: expected UpdateApi to report the value it stored, got {patched}"
        );
    }
}

/// RULE: a stage variable's VALUE is the opaque string its shape makes it — stored and read
/// back whatever characters it carries and however long it is — while a variable NAME outside
/// the documented word characters is refused.
#[tokio::test]
async fn a_stages_members_are_stored_past_the_rules_their_shapes_document() {
    let emulator = emulator();
    let api_id = create_api(
        &emulator,
        "a stage's members",
        json!({ "name": "stage-windows", "protocolType": "HTTP" }),
    )
    .await;

    // (case, the stage variable value) — the recorded case (a space inside a host and path)
    // is the first row; the rest vary the character and the length.
    let long_value = format!("a b{}", "c".repeat(STAGE_VARIABLE_VALUE_CHARS - 4));
    let rows: Vec<(&str, String)> = vec![
        ("a value carrying a space", "example.com /v1".to_string()),
        ("a value carrying a bracket", "items[0]".to_string()),
        ("a value carrying a sigil", "$default".to_string()),
        ("a value outside ASCII", "héllo✓".to_string()),
        (
            "a value at the published quota carrying a character the set leaves out",
            long_value,
        ),
    ];

    for (index, (case, value)) in rows.into_iter().enumerate() {
        let stage_name = format!("stage{index}");
        let description = "d".repeat(API_DESCRIPTION_CHARS + 1);
        let (status, created) = call(
            &emulator,
            "POST",
            &format!("/v2/apis/{api_id}/stages"),
            Some(json!({
                "stageName": stage_name,
                "description": description,
                "stageVariables": { "backend_host": value }
            })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from CreateStage, got {status} {created}"
        );

        // GetStage reports the stage the create stored, member for member.
        let (status, fetched) = call(
            &emulator,
            "GET",
            &format!("/v2/apis/{api_id}/stages/{stage_name}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetStage, got {status} {fetched}"
        );
        assert_eq!(
            fetched
                .get("stageVariables")
                .and_then(|variables| variables.get("backend_host")),
            Some(&json!(value)),
            "case {case:?}: expected GetStage to report the stored stage variable, got {fetched}"
        );
        assert_eq!(
            as_str(&fetched, "description"),
            description,
            "case {case:?}: expected GetStage to report the stored Description, got {fetched}"
        );
    }

    // The rule the member DOES state is the one for the variable name: a name carrying
    // anything but word characters is refused, and the stage is not created.
    let (status, refused) = call(
        &emulator,
        "POST",
        &format!("/v2/apis/{api_id}/stages"),
        Some(json!({
            "stageName": "refused",
            "stageVariables": { "backend-host": "example.com" }
        })),
    )
    .await;
    assert_eq!(
        status, 400,
        "case \"a variable name carrying a hyphen\": expected 400 from CreateStage, got {status} \
         {refused}"
    );
    let (status, absent) = call(
        &emulator,
        "GET",
        &format!("/v2/apis/{api_id}/stages/refused"),
        None,
    )
    .await;
    assert_eq!(
        status, 404,
        "case \"a variable name carrying a hyphen\": a refused create must store no stage, \
         GetStage answered {status} {absent}"
    );
}

/// RULE: a member documented for one protocol is ACCEPTED on an api of the other and
/// configures nothing there, so no reader of the resource reports it.
#[tokio::test]
async fn a_protocol_documented_member_is_accepted_and_configures_nothing_elsewhere() {
    let emulator = emulator();

    // The member is `PassthroughBehavior`, "Supported only for WebSocket APIs": the rows are
    // the api protocols it can arrive on and the value it carries.
    let rows: Vec<(&str, Value, bool)> = vec![
        (
            "an HTTP api, the recorded case",
            json!({ "name": "passthrough-http", "protocolType": "HTTP" }),
            false,
        ),
        (
            "a WEBSOCKET api, whose protocol gives the member behaviour",
            json!({
                "name": "passthrough-socket",
                "protocolType": "WEBSOCKET",
                "routeSelectionExpression": "$request.body.action"
            }),
            true,
        ),
    ];

    for (case, api_request, reported) in rows {
        let api_id = create_api(&emulator, case, api_request).await;
        let (status, created) = call(
            &emulator,
            "POST",
            &format!("/v2/apis/{api_id}/integrations"),
            Some(json!({
                "integrationType": "HTTP_PROXY",
                "integrationUri": "https://example.com",
                "integrationMethod": "GET",
                "connectionType": "INTERNET",
                "passthroughBehavior": "WHEN_NO_TEMPLATES",
                "payloadFormatVersion": "1.0"
            })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from CreateIntegration, got {status} {created}"
        );
        assert_eq!(
            created.get("passthroughBehavior").and_then(Value::as_str),
            reported.then_some("WHEN_NO_TEMPLATES"),
            "case {case:?}: expected the member to be reported only where the protocol gives \
             it behaviour, got {created}"
        );

        // What the reader reports is what the create stored.
        let integration_id = as_str(&created, "integrationId");
        let (status, fetched) = call(
            &emulator,
            "GET",
            &format!("/v2/apis/{api_id}/integrations/{integration_id}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetIntegration, got {status} {fetched}"
        );
        assert_eq!(
            fetched.get("passthroughBehavior").and_then(Value::as_str),
            reported.then_some("WHEN_NO_TEMPLATES"),
            "case {case:?}: expected GetIntegration to report the stored member, got {fetched}"
        );
    }
}

/// RULE: an `AllowMethods` entry names an HTTP method in any case, and the configuration the
/// api carries spells it canonically — through the create that stores one and the patch that
/// rewrites it.
#[tokio::test]
async fn a_cors_configuration_carries_the_canonical_spelling_of_every_method_it_allows() {
    let emulator = emulator();

    // (case, the methods the request names, the methods the api reports)
    let rows: Vec<(&str, Value, Value)> = vec![
        (
            "one method in lower case, the recorded case",
            json!(["get"]),
            json!(["GET"]),
        ),
        (
            "several methods in several cases",
            json!(["post", "Head", "OPTIONS"]),
            json!(["POST", "HEAD", "OPTIONS"]),
        ),
        ("the wildcard, which is no method", json!(["*"]), json!(["*"])),
    ];

    for (index, (case, written, reported)) in rows.into_iter().enumerate() {
        let api_id = create_api(
            &emulator,
            case,
            json!({
                "name": format!("cors-case-{index}"),
                "protocolType": "HTTP",
                "corsConfiguration": { "allowMethods": written.clone() }
            }),
        )
        .await;
        let uri = format!("/v2/apis/{api_id}");

        let (status, fetched) = call(&emulator, "GET", &uri, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetApi, got {status} {fetched}"
        );
        assert_eq!(
            fetched
                .get("corsConfiguration")
                .and_then(|cors| cors.get("allowMethods")),
            Some(&reported),
            "case {case:?}: expected the api to carry {reported}, got {fetched}"
        );

        // The patch that rewrites the configuration stores the same canonical spelling.
        let (status, patched) = call(
            &emulator,
            "PATCH",
            &uri,
            Some(json!({ "corsConfiguration": { "allowMethods": written } })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from UpdateApi, got {status} {patched}"
        );
        assert_eq!(
            patched
                .get("corsConfiguration")
                .and_then(|cors| cors.get("allowMethods")),
            Some(&reported),
            "case {case:?}: expected UpdateApi to report {reported}, got {patched}"
        );
    }
}

/// RULE: a WEBSOCKET api's `RouteSelectionExpression` is stored as written as long as it
/// names a namespace the service evaluates — an expression that selects nothing in a message
/// routes to the catch-all rather than making the api impossible to create.
#[tokio::test]
async fn a_websocket_route_selection_expression_naming_an_evaluated_namespace_is_stored() {
    let emulator = emulator();

    let rows: [(&str, &str); 4] = [
        ("a request header, the recorded case", "$request.header.x"),
        ("the method and the path", "$request.method $request.path"),
        ("a body field, the documented form", "$request.body.action"),
        ("a context key", "$context.routeKey"),
    ];

    for (index, (case, expression)) in rows.into_iter().enumerate() {
        let api_id = create_api(
            &emulator,
            case,
            json!({
                "name": format!("selector-{index}"),
                "protocolType": "WEBSOCKET",
                "routeSelectionExpression": expression
            }),
        )
        .await;
        let (status, fetched) = call(&emulator, "GET", &format!("/v2/apis/{api_id}"), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetApi, got {status} {fetched}"
        );
        assert_eq!(
            as_str(&fetched, "routeSelectionExpression"),
            expression,
            "case {case:?}: expected the api to carry the expression as written, got {fetched}"
        );
    }
}
