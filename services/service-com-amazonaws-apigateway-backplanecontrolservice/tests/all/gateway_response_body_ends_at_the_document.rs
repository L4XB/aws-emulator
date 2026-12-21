// SPDX-License-Identifier: CC0-1.0

//! Where a gateway-response body ENDS, over the REQUESTS that earn one refusal and over the
//! TEMPLATES an api renders it from.
//!
//! RULE under test: **the body a deployed REST stage serves for a refusal it rendered ITSELF
//! ends at that document — the endpoint appends no byte of its own to it, whatever the request
//! that earned the refusal looked like — and so does a body an api's own template rendered,
//! which is sent as written: a template whose own text ends in a line terminator keeps it and
//! no other, because the serializer neither appends one to a developer's template nor strips
//! one — and the `content-length` the answer announces is that body's own byte length.**
//!
//! Why it matters: API Gateway publishes these payloads as the text a caller may customise and
//! assert on, so a client that byte-compares, hashes or length-checks a refusal — and the
//! stage's own access log, whose `$context.responseLength` is that body's byte count — reads a
//! byte more than AWS sent for every byte appended past the document.
//!
//! The sibling `default_gateway_response_body_terminator` suite spans the refusal CLASSES of
//! one stage and what the api declares for a response type; the rows here span the two
//! dimensions it does not: WHAT about the request earned the refusal (an unmatched single
//! segment, an unmatched nested path carrying a query string, the same segment reached with
//! another verb, a verb the matched resource declares no method for) and WHICH form the
//! customized template takes (one stating no terminator of its own, one whose own text ends in
//! a line terminator, and one that is not JSON at all).
//!
//! The recorded instance the rule was read off — a `GET` of one unmatched segment under a
//! deployed stage — is the first row of the first table.

use serde_json::json;

use crate::execute_api_data_plane::{deploy, invoke, json_template, mock_resource, Invoked};
use crate::rest_api_lifecycle::{create_api, Gateway};

/// The stage every api here is deployed to.
const STAGE: &str = "logged";

/// The resource every api carries one `MOCK` `GET` method on, and the document it serves — so a
/// row can address a route that EXISTS as well as one that does not.
const ROUTE: &str = "open";
const SERVED_BODY: &str = r#"{"served": true}"#;

/// The gateway response type a request the deployment can place no route or no credential for
/// is answered through, and the exception class it reports.
const REFUSED_TYPE: &str = "MISSING_AUTHENTICATION_TOKEN";
const REFUSED_CLASS: &str = "MissingAuthenticationTokenException";

/// The default body of that response type, as its own template renders it: the compact
/// document, which is the whole body.
const REFUSED_BODY: &str = "{\"message\":\"Missing Authentication Token\"}";

/// An api with one `MOCK` `GET` route under its root, released to [`STAGE`].
async fn deployed_api(gateway: &Gateway, name: &str) -> (String, String) {
    let (api, root) = create_api(gateway, name).await;
    mock_resource(
        gateway,
        &api,
        &root,
        ROUTE,
        "GET",
        "200",
        json_template(SERVED_BODY),
    )
    .await;
    (api, root)
}

/// Assert that `answered` carries `expected` byte for byte and announces that many bytes.
fn assert_framed(case: &str, answered: &Invoked, status: u16, expected: &str) {
    assert_eq!(
        answered.status, status,
        "case {case:?}: expected the status {status}, got {} with {:?}",
        answered.status, answered.body
    );
    assert_eq!(
        answered.body.as_bytes(),
        expected.as_bytes(),
        "case {case:?}: expected the body {expected:?} byte for byte, got {:?}",
        answered.body
    );
    assert_eq!(
        answered.body.len(),
        expected.len(),
        "case {case:?}: expected {} bytes, got {}",
        expected.len(),
        answered.body.len()
    );
    assert_eq!(
        answered.header("content-length"),
        Some(expected.len().to_string().as_str()),
        "case {case:?}: expected the announced length {}, got {:?}",
        expected.len(),
        answered.header("content-length")
    );
}

/// RULE: a refusal's default body is the rendered document and nothing more — no byte follows
/// it — whatever about the request earned the refusal, and the answer announces exactly those
/// bytes.
#[tokio::test]
async fn a_refusal_ends_at_its_document_whatever_earned_it() {
    let gateway = Gateway::new();
    let (api, _root) = deployed_api(&gateway, "gateway-response-request-shapes").await;
    deploy(&gateway, &api, STAGE).await;

    // (case, verb, the path the client addresses inside the stage)
    let rows: &[(&str, &str, String)] = &[
        (
            "an unmatched single segment under the stage",
            "GET",
            format!("/{STAGE}/nope"),
        ),
        (
            "an unmatched nested path carrying a query string",
            "GET",
            format!("/{STAGE}/nope/deeper/still?page=2&after=a"),
        ),
        (
            "the same unmatched segment reached with POST",
            "POST",
            format!("/{STAGE}/nope"),
        ),
        (
            "a verb the matched resource declares no method for",
            "DELETE",
            format!("/{STAGE}/{ROUTE}"),
        ),
    ];

    for (case, verb, path) in rows {
        let answered = invoke(&gateway, &api, verb, path, &[]).await;
        assert_framed(case, &answered, 403, REFUSED_BODY);
        // The document and no more: a line feed, a space or a carriage return would be
        // whitespace this endpoint never sends.
        assert_eq!(
            &answered.body[answered.body.trim_end().len()..],
            "",
            "case {case:?}: expected the document and nothing after it, got {:?}",
            answered.body
        );
        assert_eq!(
            answered.header("x-amzn-errortype"),
            Some(REFUSED_CLASS),
            "case {case:?}: expected the class {REFUSED_CLASS:?}, got {:?}",
            answered.header("x-amzn-errortype")
        );
    }

    // The control: the route the deployment DOES serve, whose body is the integration's own
    // document, framed the same way.
    let served = invoke(&gateway, &api, "GET", &format!("/{STAGE}/{ROUTE}"), &[]).await;
    assert_framed("a route the deployment does serve", &served, 200, SERVED_BODY);
}

/// RULE: the same refusal under the api's OWN customization of its response type carries that
/// template's rendering exactly — the serializer appends no terminator to a template that
/// states none, and strips none from a template that states one.
#[tokio::test]
async fn a_customized_refusal_carries_its_template_as_written() {
    // (case, the template the api declares, the bytes the client is owed)
    let rows: &[(&str, &str, &str)] = &[
        (
            "a template stating no terminator of its own",
            r#"{"refused":"no route"}"#,
            r#"{"refused":"no route"}"#,
        ),
        (
            "a template whose own text ends in a line terminator",
            "{\"refused\":\"no route\"}\n",
            "{\"refused\":\"no route\"}\n",
        ),
        (
            "a template that is not JSON at all",
            "no route here",
            "no route here",
        ),
    ];

    for (index, (case, template, expected)) in rows.iter().enumerate() {
        let gateway = Gateway::new();
        let (api, _root) =
            deployed_api(&gateway, &format!("gateway-response-template-{index}")).await;
        let stored = gateway
            .call(
                "PUT",
                &format!("/restapis/{api}/gatewayresponses/{REFUSED_TYPE}"),
                Some(json!({
                    "responseTemplates": { "application/json": template },
                })),
            )
            .await;
        assert_eq!(
            stored.status, 201,
            "case {case:?}: expected PutGatewayResponse to answer 201, got {} with {:?}",
            stored.status, stored.body
        );
        deploy(&gateway, &api, STAGE).await;

        let answered = invoke(&gateway, &api, "GET", &format!("/{STAGE}/nope"), &[]).await;
        assert_framed(case, &answered, 403, expected);
    }
}
