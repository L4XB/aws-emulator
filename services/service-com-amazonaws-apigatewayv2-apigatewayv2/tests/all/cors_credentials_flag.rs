// SPDX-License-Identifier: CC0-1.0

//! The members of the CORS configuration an api carries, through every writer of that
//! configuration and every reader of it.
//!
//! The rule these cases assert, one level above the recorded case (an HTTP api patched with
//! a `CorsConfiguration` naming one origin, one method and a `MaxAge`, then read back):
//!
//! > The CORS configuration an api CARRIES holds exactly the `Cors` members the writer
//! > supplied — not one member of the shape carries a `@default` or is `@required`, so a
//! > member left unsaid has no modelled value and is stored and reported absent — and every
//! > reader of the RESOURCE (`CreateApi`'s and `UpdateApi`'s own answer, `GetApi`) echoes
//! > that exact key set back. Only a reader that writes the policy out IN FULL, the exported
//! > definition's `x-amazon-apigateway-cors` extension, states `allowCredentials` for a
//! > configuration that left it unsaid, because a policy allowing no credentialed request
//! > allows them not at all.
//!
//! `smithy_query(query="shape", shape="Cors")` is where the members and their wire names come
//! from: `AllowCredentials` ("specifies whether credentials are included in the CORS
//! request") targets `__boolean` and travels as `allowCredentials`, beside the
//! `allowHeaders`/`allowMethods`/`allowOrigins`/`exposeHeaders` collections and `maxAge`;
//! none of the six carries `@default` or `@required`.
//!
//! The rows span what the rule generalises over: which members the configuration carries and
//! which it leaves unsaid (the flag among them, written off, written on, or absent), how many
//! entries each list holds, the wildcard entry, the published bounds of `Cors$MaxAge`, and
//! which writer stored the document (the create, a patch, and an import of an exported
//! definition).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_export::{export_text, OAS30};
use crate::api_lifecycle::{as_str, call, emulator, exported_cors};

/// The extension an exported definition states the api's CORS configuration under — the
/// key this service's own definition reader reads it from.
const CORS_EXTENSION: &str = "x-amazon-apigateway-cors";

/// One CORS configuration a writer is handed, and the flag an exported definition states for
/// it.
struct Row {
    case: &'static str,
    /// The `CorsConfiguration` as the request writes it — which is also, member for member,
    /// what every reader of the RESOURCE must report.
    written: Value,
    /// The value of `allowCredentials` the exported definition's CORS extension carries.
    expected: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the flag left unsaid beside one origin, one method, one header and a \
                   MaxAge (the recorded shape of the document)",
            written: json!({
                "allowOrigins": ["https://shop.example.com"],
                "allowMethods": ["GET"],
                "allowHeaders": ["authorization"],
                "maxAge": 120
            }),
            expected: false,
        },
        Row {
            case: "the flag left unsaid beside one origin alone",
            written: json!({ "allowOrigins": ["https://example.com"] }),
            expected: false,
        },
        Row {
            case: "the flag left unsaid beside one origin, one method and a MaxAge (the \
                   recorded shape of the patched document)",
            written: json!({
                "allowOrigins": ["https://example.com"],
                "allowMethods": ["GET"],
                "maxAge": 600
            }),
            expected: false,
        },
        Row {
            case: "the flag left unsaid beside the wildcard origin",
            written: json!({ "allowOrigins": ["*"] }),
            expected: false,
        },
        Row {
            case: "the flag left unsaid beside several entries per list and MaxAge at its \
                   published minimum, -1",
            written: json!({
                "allowOrigins": ["https://one.example.com", "https://two.example.com"],
                "allowMethods": ["GET", "POST", "OPTIONS"],
                "allowHeaders": ["content-type", "x-api-key"],
                "exposeHeaders": ["x-trace", "x-request-id"],
                "maxAge": -1
            }),
            expected: false,
        },
        Row {
            case: "the flag left unsaid beside MaxAge at its published maximum, 86400",
            written: json!({
                "allowOrigins": ["https://example.com"],
                "maxAge": 86400
            }),
            expected: false,
        },
        Row {
            case: "the flag written off",
            written: json!({ "allowOrigins": ["*"], "allowCredentials": false }),
            expected: false,
        },
        Row {
            case: "the flag written on",
            written: json!({
                "allowOrigins": ["https://example.com"],
                "allowMethods": ["GET"],
                "allowCredentials": true
            }),
            expected: true,
        },
        Row {
            case: "the flag written on beside no other member",
            written: json!({ "allowCredentials": true }),
            expected: true,
        },
    ]
}

/// Create one HTTP api carrying `cors`, asserted to have been created, and return
/// `(ApiId, the created record)`.
async fn create_api(
    emulator: &MultiServiceRouter,
    case: &str,
    name: &str,
    cors: &Value,
) -> (String, Value) {
    let (status, created) = call(
        emulator,
        "POST",
        "/v2/apis",
        Some(json!({
            "name": name,
            "protocolType": "HTTP",
            "corsConfiguration": cors.clone()
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateApi, got {status} {created}"
    );
    (as_str(&created, "apiId"), created)
}

/// Create one HTTP api carrying NO CORS configuration, asserted to have been created, and
/// return `(ApiId, the created record)` — the api a patch states the whole document on.
async fn create_api_without_cors(
    emulator: &MultiServiceRouter,
    case: &str,
    name: &str,
) -> (String, Value) {
    let (status, created) = call(
        emulator,
        "POST",
        "/v2/apis",
        Some(json!({ "name": name, "protocolType": "HTTP" })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateApi, got {status} {created}"
    );
    (as_str(&created, "apiId"), created)
}

#[tokio::test]
async fn a_created_api_carries_exactly_the_members_its_configuration_was_written_with() {
    let emulator = emulator();

    for (index, row) in rows().into_iter().enumerate() {
        let expected = row.written.clone();
        let (api_id, created) = create_api(
            &emulator,
            row.case,
            &format!("cors-flag-create-{index}"),
            &row.written,
        )
        .await;
        assert_eq!(
            created.get("corsConfiguration"),
            Some(&expected),
            "case {:?}: CreateApi must report the configuration the api carries; expected \
             {expected}, got {created}",
            row.case
        );

        // What the api carries is what a later caller sees, not just what the create said.
        let (status, fetched) = call(&emulator, "GET", &format!("/v2/apis/{api_id}"), None).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected 200 from GetApi, got {status} {fetched}",
            row.case
        );
        assert_eq!(
            fetched.get("corsConfiguration"),
            Some(&expected),
            "case {:?}: GetApi must report the configuration the api carries; expected \
             {expected}, got {fetched}",
            row.case
        );
        // And no member the request left unsaid was materialised into the resource.
        let reported = fetched["corsConfiguration"]
            .as_object()
            .cloned()
            .unwrap_or_default();
        for member in [
            "allowCredentials",
            "allowHeaders",
            "allowMethods",
            "allowOrigins",
            "exposeHeaders",
            "maxAge",
        ] {
            assert_eq!(
                reported.contains_key(member),
                row.written.get(member).is_some(),
                "case {:?}: {member} must be reported exactly when it was configured, got \
                 {fetched}",
                row.case
            );
        }
    }
}

#[tokio::test]
async fn a_patched_configuration_carries_exactly_the_members_the_patch_named() {
    let emulator = emulator();

    for (index, row) in rows().into_iter().enumerate() {
        // The api starts out carrying NO configuration at all, so the patch is the whole
        // document it ends up with: there is no stored member for the patch to keep, which
        // is what makes the key set asserted below the patch's own. (A patch of an api that
        // already carries one keeps the members it does not name — that is
        // `api_update`'s CORS table and `crate::state::patched_cors_configuration`.)
        let (api_id, _) = create_api_without_cors(
            &emulator,
            row.case,
            &format!("cors-flag-patch-{index}"),
        )
        .await;

        let expected = row.written.clone();
        let (status, updated) = call(
            &emulator,
            "PATCH",
            &format!("/v2/apis/{api_id}"),
            Some(json!({ "corsConfiguration": row.written })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {:?}: expected 201 from UpdateApi, got {status} {updated}",
            row.case
        );
        assert_eq!(
            updated.get("corsConfiguration"),
            Some(&expected),
            "case {:?}: UpdateApi must report the configuration the api carries; expected \
             {expected}, got {updated}",
            row.case
        );

        let (_, fetched) = call(&emulator, "GET", &format!("/v2/apis/{api_id}"), None).await;
        assert_eq!(
            fetched.get("corsConfiguration"),
            Some(&expected),
            "case {:?}: GetApi must report what UpdateApi stored; expected {expected}, got \
             {fetched}",
            row.case
        );
    }
}

#[tokio::test]
async fn an_exported_definition_states_the_credentials_flag_and_re_imports_with_it() {
    let emulator = emulator();

    for (index, row) in rows().into_iter().enumerate() {
        let expected = exported_cors(&row.written);
        assert_eq!(
            expected.get("allowCredentials"),
            Some(&json!(row.expected)),
            "case {:?}: the exported flag must be {}, got {expected}",
            row.case,
            row.expected
        );
        let (api_id, _) = create_api(
            &emulator,
            row.case,
            &format!("cors-flag-export-{index}"),
            &row.written,
        )
        .await;
        // One route behind one integration, so the exported document describes an api a
        // reader resolves rather than an empty one.
        let (status, integration) = call(
            &emulator,
            "POST",
            &format!("/v2/apis/{api_id}/integrations"),
            Some(json!({
                "integrationType": "HTTP_PROXY",
                "integrationUri": "https://upstream.example.com/orders",
                "integrationMethod": "GET",
                "payloadFormatVersion": "1.0"
            })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {:?}: expected 201 from CreateIntegration, got {status} {integration}",
            row.case
        );
        let (status, route) = call(
            &emulator,
            "POST",
            &format!("/v2/apis/{api_id}/routes"),
            Some(json!({
                "routeKey": "GET /orders",
                "target": format!("integrations/{}", as_str(&integration, "integrationId"))
            })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {:?}: expected 201 from CreateRoute, got {status} {route}",
            row.case
        );

        let (status, text) = export_text(
            &emulator,
            &api_id,
            OAS30,
            "outputType=JSON&exportVersion=1.0&includeExtensions=true",
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected 200 from ExportApi, got {status} {text}",
            row.case
        );
        let document: Value = serde_json::from_str(&text).unwrap_or_else(|error| {
            panic!(
                "case {:?}: the JSON output type must parse as JSON, got {error}: {text}",
                row.case
            )
        });
        assert_eq!(
            document.get(CORS_EXTENSION),
            Some(&expected),
            "case {:?}: the exported extension must state the configuration the api \
             carries; expected {expected}, got {document}",
            row.case
        );

        // And the document read back by this service's own reader describes an api carrying
        // the configuration the DOCUMENT states — the flag among its members, because the
        // document names it.
        let (status, imported) = call(&emulator, "PUT", "/v2/apis", Some(json!({ "body": text })))
            .await;
        assert_eq!(
            status, 200,
            "case {:?}: an exported definition must import, got {status} {imported}",
            row.case
        );
        assert_eq!(
            imported.get("corsConfiguration"),
            Some(&expected),
            "case {:?}: the re-imported api must carry the same configuration; expected \
             {expected}, got {imported}",
            row.case
        );
        let copy_id = as_str(&imported, "apiId");
        let (_, fetched) = call(&emulator, "GET", &format!("/v2/apis/{copy_id}"), None).await;
        assert_eq!(
            fetched.get("corsConfiguration"),
            Some(&expected),
            "case {:?}: GetApi on the copy must report the same configuration; expected \
             {expected}, got {fetched}",
            row.case
        );
    }
}

#[tokio::test]
async fn an_api_carrying_no_configuration_carries_no_credentials_flag() {
    let emulator = emulator();

    // The flag belongs to a configuration: an api that carries none — because it was created
    // without one, because its protocol can carry none ("Supported only for HTTP APIs",
    // `CreateApi$CorsConfiguration`), or because the configuration was deleted — states
    // nothing about credentials at all.
    let cases = [
        (
            "an HTTP api created without a CorsConfiguration",
            json!({ "name": "cors-flag-none-http", "protocolType": "HTTP" }),
        ),
        (
            "a WebSocket api, which can carry no CorsConfiguration",
            json!({
                "name": "cors-flag-none-socket",
                "protocolType": "WEBSOCKET",
                "routeSelectionExpression": "$request.body.action"
            }),
        ),
    ];
    for (case, request) in cases {
        let (status, created) = call(&emulator, "POST", "/v2/apis", Some(request)).await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from CreateApi, got {status} {created}"
        );
        let api_id = as_str(&created, "apiId");
        let (_, fetched) = call(&emulator, "GET", &format!("/v2/apis/{api_id}"), None).await;
        assert_eq!(
            fetched.get("corsConfiguration"),
            None,
            "case {case:?}: an api carrying no configuration states no CORS member, got \
             {fetched}"
        );
    }

    // And an api whose configuration was deleted is such an api as well.
    let (api_id, _) = create_api(
        &emulator,
        "an api whose configuration is deleted",
        "cors-flag-deleted",
        &json!({ "allowOrigins": ["https://example.com"] }),
    )
    .await;
    let (status, body) = call(
        &emulator,
        "DELETE",
        &format!("/v2/apis/{api_id}/cors"),
        None,
    )
    .await;
    assert_eq!(
        status, 204,
        "expected 204 from DeleteCorsConfiguration, got {status} {body}"
    );
    let (_, fetched) = call(&emulator, "GET", &format!("/v2/apis/{api_id}"), None).await;
    assert_eq!(
        fetched.get("corsConfiguration"),
        None,
        "a deleted configuration leaves no flag behind, got {fetched}"
    );
    let (status, text) = export_text(
        &emulator,
        &api_id,
        OAS30,
        "outputType=JSON&includeExtensions=true",
    )
    .await;
    assert_eq!(
        status, 200,
        "expected 200 from ExportApi, got {status} {text}"
    );
    let document: Value = serde_json::from_str(&text).expect("the export parses as JSON");
    assert_eq!(
        document.get(CORS_EXTENSION),
        None,
        "an api carrying no configuration exports no CORS extension, got {document}"
    );
}
