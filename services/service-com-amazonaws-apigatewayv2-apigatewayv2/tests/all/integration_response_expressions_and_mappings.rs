// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the two expressions an `IntegrationResponse` carries: the
//! `TemplateSelectionExpression` it is written with, and the mapping each entry of its
//! `ResponseParameters` declares.
//!
//! The rules these cases assert:
//!
//! * A selection expression may read the variable namespaces the LEG it is evaluated on has
//!   values for. An integration response's `TemplateSelectionExpression` is evaluated after
//!   the backend answered, so beside the request, the context and the stage variables it may
//!   read what the integration itself answered — the status, the headers and the body of the
//!   integration's response — and an expression naming any of those is stored and reported
//!   back. Only a reference naming a namespace no leg reads is refused 400.
//! * An integration response's `ResponseParameters` declare a PARAMETER MAPPING, and API
//!   Gateway performs that transformation for apis of one protocol type only: "Supported only
//!   for HTTP APIs. You use response parameters to transform the HTTP response from a backend
//!   integration before returning the response to clients"
//!   (`smithy_query(query="doc",shape="Integration",member="ResponseParameters")`). An
//!   integration response belongs to the WebSocket two-way model, whose reply is a frame
//!   carrying no parameter a mapping could fill, so a mapping declared on one — in any of the
//!   mapping languages a caller can write one in — is refused 400 with the mapping-validation
//!   sentence naming that mapping, and stores nothing. A map that declares NO mapping asks for
//!   no transformation and is accepted.
//! * Both rules hold for every writer of an integration response, the create and the patch,
//!   and what a create stored is what `GetIntegrationResponse` and `GetIntegrationResponses`
//!   report.
//!
//! The rows span what the rules generalise over: WHICH namespace an expression reads, the
//! spelling and casing it is written in, the mapping LANGUAGE a refused entry is written in,
//! how a request declares no mapping at all, and which operation carried the request.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{as_str, call, carries_nothing, emulator, error_code};

/// AWS's refusal of a parameter mapping it will not perform: fixed text but the mapping
/// itself, which is named as the request wrote it.
fn invalid_mapping_message(mapping: &str) -> String {
    format!(
        "Invalid mapping expression specified: Validation Result: warnings : [], errors : \
         [Invalid mapping expression specified: {mapping}]"
    )
}

/// A WebSocket api: integration responses are a WebSocket-only resource.
fn websocket_api(name: &str) -> Value {
    json!({
        "name": name,
        "protocolType": "WEBSOCKET",
        "routeSelectionExpression": "$request.body.action"
    })
}

/// Create one api and return its id.
async fn create_api(emulator: &MultiServiceRouter, case: &str, name: &str) -> String {
    let (status, body) = call(emulator, "POST", "/v2/apis", Some(websocket_api(name))).await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateApi, got {status} {body}"
    );
    as_str(&body, "apiId")
}

/// Create one `MOCK` integration under `api_id` and return the collection URI of its
/// integration responses.
async fn integration_responses_uri(
    emulator: &MultiServiceRouter,
    case: &str,
    api_id: &str,
) -> String {
    let (status, body) = call(
        emulator,
        "POST",
        &format!("/v2/apis/{api_id}/integrations"),
        Some(json!({ "integrationType": "MOCK" })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateIntegration, got {status} {body}"
    );
    let integration_id = as_str(&body, "integrationId");
    format!("/v2/apis/{api_id}/integrations/{integration_id}/integrationresponses")
}

/// A `$default`-keyed integration response carrying `members`.
fn request(key: &str, members: Value) -> Value {
    let mut request = json!({ "integrationResponseKey": key });
    let (Value::Object(request_members), Value::Object(carried)) = (&mut request, members) else {
        panic!("both the request and the members merged onto it are objects");
    };
    for (member, value) in carried {
        request_members.insert(member, value);
    }
    request
}

#[tokio::test]
async fn a_template_selection_expression_may_read_what_the_integration_answered() {
    let emulator = emulator();
    let case = "the expressions an integration response is selected by";
    let api_id = create_api(&emulator, case, "ir-expression-api").await;
    let uri = integration_responses_uri(&emulator, case, &api_id).await;

    // Rows span the namespaces this leg reads — the four documented
    // `$integration.response.…` forms, the request, the context and the stage variables —
    // each spelling a reference takes, the casing it may be written in, and an escaped
    // literal, which is no reference at all.
    let accepted: &[(&str, &str)] = &[
        ("the status the integration answered with", "$integration.response.statuscode"),
        ("the same expression braced", "${integration.response.statuscode}"),
        ("a header of the integration's response", "$integration.response.header.x-trace"),
        (
            "a multi-value header of it",
            "$integration.response.multivalueheader.x-trace",
        ),
        (
            "a JSON expression over its body",
            "$integration.response.body.meta.kind",
        ),
        ("the namespace written in another case", "$Integration.Response.StatusCode"),
        ("a field of the request", "$request.body.action"),
        ("a context variable", "$context.routeKey"),
        ("a stage variable", "$stageVariables.table"),
        ("an escaped literal, which names no variable", "\\$default"),
        ("literal text", "selected"),
    ];
    for (index, (row, expression)) in accepted.iter().enumerate() {
        // One key per row: an integration holds at most one response per selection key.
        let key = format!("/{}/", 200 + index);
        let (status, created) = call(
            &emulator,
            "POST",
            &uri,
            Some(request(&key, json!({ "templateSelectionExpression": expression }))),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {row:?}: expected 201 for the template selection expression \
             {expression:?}, got {status} {created}"
        );
        assert_eq!(
            as_str(&created, "templateSelectionExpression"),
            *expression,
            "case {row:?}: expected the create to report the expression as written, got \
             {created}"
        );

        // And what the create stored is what a later read reports: the round trip through
        // the integration response's own reader and through the collection.
        let response_id = as_str(&created, "integrationResponseId");
        let (status, fetched) = call(&emulator, "GET", &format!("{uri}/{response_id}"), None).await;
        assert_eq!(
            status, 200,
            "case {row:?}: expected 200 from GetIntegrationResponse, got {status} {fetched}"
        );
        assert_eq!(
            as_str(&fetched, "templateSelectionExpression"),
            *expression,
            "case {row:?}: expected the read-back to report the stored expression, got \
             {fetched}"
        );
        let (status, listed) = call(&emulator, "GET", &uri, None).await;
        assert_eq!(
            status, 200,
            "case {row:?}: expected 200 from GetIntegrationResponses, got {status} {listed}"
        );
        let found = listed["items"]
            .as_array()
            .expect("the collection reports its items")
            .iter()
            .find(|item| as_str(item, "integrationResponseId") == response_id)
            .cloned();
        assert_eq!(
            found.as_ref().map(|item| as_str(item, "templateSelectionExpression")),
            Some((*expression).to_string()),
            "case {row:?}: expected the listed entry to carry the stored expression, got \
             {listed}"
        );
    }

    // A reference naming a namespace NO leg reads is still refused, and stores nothing.
    let refused: &[(&str, &str)] = &[
        ("the method response, which is not a source", "$method.response.header.x-trace"),
        ("a namespace this service does not evaluate", "$nosuchthing.value"),
        ("an unescaped selection key", "$default"),
    ];
    for (row, expression) in refused {
        let (status, body) = call(
            &emulator,
            "POST",
            &uri,
            Some(request(
                "$default",
                json!({ "templateSelectionExpression": expression }),
            )),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {row:?}: expected 400 for the template selection expression \
             {expression:?}, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "BadRequestException",
            "case {row:?}: expected BadRequestException, got {body}"
        );
        let (status, listed) = call(&emulator, "GET", &uri, None).await;
        assert_eq!(
            status, 200,
            "case {row:?}: expected 200 from GetIntegrationResponses, got {status} {listed}"
        );
        let keys: Vec<String> = listed["items"]
            .as_array()
            .expect("the collection reports its items")
            .iter()
            .map(|item| as_str(item, "integrationResponseKey"))
            .collect();
        assert!(
            !keys.contains(&"$default".to_string()),
            "case {row:?}: a refused create must store nothing, got {keys:?}"
        );
    }
}

#[tokio::test]
async fn a_mapping_declared_on_an_integration_response_is_refused_and_stores_nothing() {
    let emulator = emulator();
    let case = "the mappings an integration response declares";
    let api_id = create_api(&emulator, case, "ir-mapping-api").await;
    let uri = integration_responses_uri(&emulator, case, &api_id).await;

    // Rows span the mapping LANGUAGES a caller can write an entry in — the one the member's
    // own documentation describes (a method response header mapped from the integration's
    // response, from a JSON expression over its body, and from a static value), the
    // `<action>:<operand>` one an HTTP api's integrations are transformed with, the
    // destination form a WebSocket integration maps a REQUEST with, and a bare parameter name
    // — and the casing each is written in. Every one of them is a transformation this protocol
    // performs none of, so each is refused and named in the refusal.
    let refused: &[(&str, &str, &str)] = &[
        (
            "a method response header mapped from the integration's response",
            "method.response.header.x-trace",
            "integration.response.header.x-trace",
        ),
        (
            "one mapped from a JSON expression over its body",
            "method.response.header.x-kind",
            "integration.response.body.meta.kind",
        ),
        (
            "one mapped from a static value",
            "method.response.header.x-source",
            "'mock'",
        ),
        (
            "one mapped from the empty static value",
            "method.response.header.x-empty",
            "''",
        ),
        (
            "a mapping written in another case",
            "Method.Response.Header.X-Trace",
            "Integration.Response.Header.X-Trace",
        ),
        (
            "a mapping of the HTTP api's transformation language",
            "append:header.x-trace",
            "'mock'",
        ),
        (
            "a mapping of the WebSocket request language",
            "integration.response.header.x-trace",
            "'mock'",
        ),
        ("a bare parameter name", "x-trace", "'mock'"),
    ];
    for (row, key, value) in refused {
        let (status, body) = call(
            &emulator,
            "POST",
            &uri,
            Some(request(
                "$default",
                json!({ "responseParameters": { *key: *value } }),
            )),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {row:?}: expected 400 for the mapping ({key:?}, {value:?}), got {status} \
             {body}"
        );
        assert_eq!(
            error_code(&body),
            "BadRequestException",
            "case {row:?}: expected BadRequestException, got {body}"
        );
        let expected = invalid_mapping_message(key);
        assert_eq!(
            as_str(&body, "message"),
            expected,
            "case {row:?}: expected the refusal to name the mapping, got {body}"
        );
        let (status, listed) = call(&emulator, "GET", &uri, None).await;
        assert_eq!(
            status, 200,
            "case {row:?}: expected 200 from GetIntegrationResponses, got {status} {listed}"
        );
        let keys: Vec<String> = listed["items"]
            .as_array()
            .expect("the collection reports its items")
            .iter()
            .map(|item| as_str(item, "integrationResponseKey"))
            .collect();
        assert!(
            !keys.contains(&"$default".to_string()),
            "case {row:?}: a refused create must store nothing, got {keys:?}"
        );
    }

    // A map that declares NO mapping asks for no transformation: the rows span the ways a
    // request declares nothing — a map it sent empty, and one whose every entry it carried
    // with no source behind it — and each is accepted, storing no parameter.
    for (index, (row, parameters)) in [
        ("a map sent empty", json!({})),
        (
            "a map whose every entry was carried empty",
            json!({
                "method.response.header.x-cleared": "",
                "method.response.header.x-also": ""
            }),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let selection_key = format!("/{}/", 200 + index);
        let (status, created) = call(
            &emulator,
            "POST",
            &uri,
            Some(request(
                &selection_key,
                json!({ "responseParameters": parameters }),
            )),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {row:?}: expected 201 for a map declaring nothing, got {status} {created}"
        );
        assert!(
            carries_nothing(&created, "responseParameters"),
            "case {row:?}: expected the create to store no parameter, got {created}"
        );
        let response_id = as_str(&created, "integrationResponseId");
        let (status, fetched) = call(&emulator, "GET", &format!("{uri}/{response_id}"), None).await;
        assert_eq!(
            status, 200,
            "case {row:?}: expected 200 from GetIntegrationResponse, got {status} {fetched}"
        );
        assert!(
            carries_nothing(&fetched, "responseParameters"),
            "case {row:?}: expected the read-back to report no parameter, got {fetched}"
        );
    }
}

#[tokio::test]
async fn a_patch_is_held_to_the_same_two_rules_and_a_refused_one_stores_nothing() {
    let emulator = emulator();
    let case = "a patch of an integration response";
    let api_id = create_api(&emulator, case, "ir-patch-api").await;
    let uri = integration_responses_uri(&emulator, case, &api_id).await;

    let (status, created) = call(
        &emulator,
        "POST",
        &uri,
        Some(request(
            "$default",
            json!({
                "templateSelectionExpression": "$integration.response.statuscode",
                "responseTemplates": { "application/json": "$input.body" }
            }),
        )),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateIntegrationResponse, got {status} {created}"
    );
    let member = format!("{uri}/{}", as_str(&created, "integrationResponseId"));

    // The patch reads the integration's own response too, so the expressions of that leg are
    // accepted here as well.
    for (row, expression) in [
        ("a header of the integration's response", "$integration.response.header.x-kind"),
        ("a field of the request", "$request.body.action"),
    ] {
        let (status, patched) = call(
            &emulator,
            "PATCH",
            &member,
            Some(json!({ "templateSelectionExpression": expression })),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {row:?}: expected 200 from UpdateIntegrationResponse, got {status} {patched}"
        );
        assert_eq!(
            as_str(&patched, "templateSelectionExpression"),
            expression,
            "case {row:?}: expected the patch to report the expression as written, got \
             {patched}"
        );
    }

    // A patch declaring a mapping is refused by the same rule and with the same sentence, and
    // leaves the stored record exactly as it was.
    for (row, key, value) in [
        (
            "a method response header mapped from a static value",
            "method.response.header.x-source",
            "'mock'",
        ),
        (
            "a mapping of the HTTP api's transformation language",
            "append:header.x-trace",
            "'mock'",
        ),
    ] {
        let (status, body) = call(
            &emulator,
            "PATCH",
            &member,
            Some(json!({ "responseParameters": { key: value } })),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {row:?}: expected 400 for the mapping ({key:?}, {value:?}), got {status} \
             {body}"
        );
        let expected = invalid_mapping_message(key);
        assert_eq!(
            as_str(&body, "message"),
            expected,
            "case {row:?}: expected the refusal to name the mapping, got {body}"
        );
        let (status, fetched) = call(&emulator, "GET", &member, None).await;
        assert_eq!(
            status, 200,
            "case {row:?}: expected 200 from GetIntegrationResponse, got {status} {fetched}"
        );
        assert!(
            carries_nothing(&fetched, "responseParameters"),
            "case {row:?}: expected the refused patch to leave no parameter stored, got \
             {fetched}"
        );
        let templates = json!({ "application/json": "$input.body" });
        assert_eq!(
            fetched.get("responseTemplates"),
            Some(&templates),
            "case {row:?}: expected the refused patch to leave {templates} stored, got \
             {fetched}"
        );
    }
}
