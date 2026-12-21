// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for deleting a child resource API Gateway MANAGES.
//!
//! The rule these cases assert: **a child resource API Gateway created together with its
//! api and reports as `apiGatewayManaged` belongs to the service, not to the caller, so a
//! delete addressed at it is accepted with that operation's own empty success and removes
//! NOTHING — the record stays readable, listed and patchable exactly as it was, and only
//! deleting the api that owns it takes it away.** Quick create is what mints such a set:
//! "Quick create produces an API with an integration, a default catch-all route, and a
//! default stage which is configured to automatically deploy changes"
//! (`smithy_query(query="doc", shape="CreateApiRequest", member="Target")`), and each of
//! the three reports the member — `Stage$ApiGatewayManaged` ("If you created an API using
//! quick create, the $default stage is managed by API Gateway"),
//! `Route$ApiGatewayManaged` and `Integration$ApiGatewayManaged` ("You can update a managed
//! integration, but you can't delete it").
//!
//! Who OWNS the record is what decides, never the name or id it is addressed by: the last
//! case creates a `$default` stage and an integration of the CALLER's own and pins that
//! both are removed by the very same delete.
//!
//! The rows span what the rule generalises over: which managed child is addressed (stage,
//! route, integration), the `Target` form quick create was given (a fully qualified URL and
//! a Lambda function ARN — the two forms `CreateApi$Target` names), the `RouteKey` the api
//! was created with (none, the catch-all, a method-and-path key), and how many times the
//! delete is retried. The recorded case this suite was written for — a caller deleting the
//! managed `$default` stage of a quick-created HTTP API and then reconfiguring and reading
//! it back — is the second test.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{as_str, call, emulator, error_code};

/// One managed child resource: the collection segment of its URI and the output member it
/// is addressed by.
struct Child {
    collection: &'static str,
    id_member: &'static str,
}

/// Every child quick create mints with the api, in the order the api's own docs name them.
const MANAGED_CHILDREN: &[Child] = &[
    Child {
        collection: "integrations",
        id_member: "integrationId",
    },
    Child {
        collection: "routes",
        id_member: "routeId",
    },
    Child {
        collection: "stages",
        id_member: "stageName",
    },
];

/// One quick-create api: the case it stands for and the `CreateApi` body that mints it.
struct Row {
    case: &'static str,
    request: Value,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "quick create over a fully qualified URL, with no RouteKey of its own",
            request: json!({
                "name": "managed-children-url",
                "protocolType": "HTTP",
                "target": "https://example.com/upstream"
            }),
        },
        Row {
            case: "quick create over a Lambda function ARN, on the catch-all route key",
            request: json!({
                "name": "managed-children-function",
                "protocolType": "HTTP",
                "routeKey": "$default",
                "target": "arn:aws:lambda:eu-west-1:000000000000:function:managed-children"
            }),
        },
        Row {
            case: "quick create on a method-and-path route key",
            request: json!({
                "name": "managed-children-method-key",
                "protocolType": "HTTP",
                "routeKey": "GET /items",
                "target": "https://example.com/items"
            }),
        },
        Row {
            case: "quick create on a greedy proxy route key, with a description and a tag",
            request: json!({
                "name": "managed-children-proxy-key",
                "protocolType": "HTTP",
                "description": "an api whose children the service owns",
                "routeKey": "ANY /{proxy+}",
                "target": "https://example.com/proxy",
                "tags": { "owner": "platform" }
            }),
        },
    ]
}

/// Create one api and answer its `ApiId`.
async fn create_api(emulator: &MultiServiceRouter, case: &str, request: &Value) -> String {
    let (status, created) = call(emulator, "POST", "/v2/apis", Some(request.clone())).await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateApi, got {status} {created}"
    );
    as_str(&created, "apiId")
}

/// The items one of an api's child collections reports.
async fn list_children(
    emulator: &MultiServiceRouter,
    case: &str,
    api_id: &str,
    collection: &str,
) -> Vec<Value> {
    let (status, listed) = call(
        emulator,
        "GET",
        &format!("/v2/apis/{api_id}/{collection}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 listing {collection}, got {status} {listed}"
    );
    listed
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// `(status, body)` of the read that addresses one child.
async fn get_child(
    emulator: &MultiServiceRouter,
    api_id: &str,
    collection: &str,
    id: &str,
) -> (u16, Value) {
    call(
        emulator,
        "GET",
        &format!("/v2/apis/{api_id}/{collection}/{id}"),
        None,
    )
    .await
}

/// `(status, body)` of the delete that addresses one child.
async fn delete_child(
    emulator: &MultiServiceRouter,
    api_id: &str,
    collection: &str,
    id: &str,
) -> (u16, Value) {
    call(
        emulator,
        "DELETE",
        &format!("/v2/apis/{api_id}/{collection}/{id}"),
        None,
    )
    .await
}

#[tokio::test]
async fn an_api_gateway_managed_child_outlives_a_delete_that_addresses_it() {
    let emulator = emulator();

    for row in rows() {
        let case = row.case;
        let api_id = create_api(&emulator, case, &row.request).await;

        for child in MANAGED_CHILDREN {
            let collection = child.collection;
            let listed = list_children(&emulator, case, &api_id, collection).await;
            let managed: Vec<&Value> = listed
                .iter()
                .filter(|item| item.get("apiGatewayManaged") == Some(&json!(true)))
                .collect();
            assert_eq!(
                managed.len(),
                1,
                "case {case:?}: expected quick create to mint exactly one managed \
                 {collection} entry, got {listed:?}"
            );
            let id = as_str(managed[0], child.id_member);

            let (status, before) = get_child(&emulator, &api_id, collection, &id).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200 reading the managed {collection} entry {id:?}, \
                 got {status} {before}"
            );
            assert_eq!(
                before.get("apiGatewayManaged"),
                Some(&json!(true)),
                "case {case:?}: expected the {collection} entry {id:?} to report as managed, \
                 got {before}"
            );

            // Twice, so a caller that retries its delete is told the same thing every time
            // and the record is still there after both.
            for attempt in 1..=2 {
                let (status, body) = delete_child(&emulator, &api_id, collection, &id).await;
                assert_eq!(
                    status, 204,
                    "case {case:?}: attempt {attempt}: expected 204 deleting the managed \
                     {collection} entry {id:?}, got {status} {body}"
                );
                assert_eq!(
                    body,
                    Value::Null,
                    "case {case:?}: attempt {attempt}: a 204 carries no body, got {body}"
                );

                let (status, after) = get_child(&emulator, &api_id, collection, &id).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: attempt {attempt}: expected the managed {collection} \
                     entry {id:?} to outlive the delete, got {status} {after}"
                );
                assert_eq!(
                    after, before,
                    "case {case:?}: attempt {attempt}: a delete that removes nothing must \
                     leave the managed {collection} entry exactly as it was, got {after}"
                );

                let ids: Vec<String> = list_children(&emulator, case, &api_id, collection)
                    .await
                    .iter()
                    .map(|item| as_str(item, child.id_member))
                    .collect();
                assert_eq!(
                    ids,
                    vec![id.clone()],
                    "case {case:?}: attempt {attempt}: expected the api to still list its \
                     managed {collection} entry, got {ids:?}"
                );
            }
        }
    }
}

/// The managed `$default` stage is still the caller's to CONFIGURE after a delete that
/// addressed it: `UpdateStage` patches the record the delete left in place, and `GetStage`
/// reports what the patch wrote, beside the members the service supplied when quick create
/// minted the stage.
///
/// The rows vary the `Description` the patch carries — the member `UpdateStage$Description`
/// targets is `StringWithLengthBetween0And1024`
/// (`smithy_query(query="shape", shape="StringWithLengthBetween0And1024")`), so they span
/// its empty and 1024-character bounds, where an empty one asks for the stored description
/// to be removed.
#[tokio::test]
async fn the_managed_default_stage_takes_an_update_after_a_delete_and_reads_back() {
    let max_description = "d".repeat(1024);
    // Each row carries its own label, so every assertion message names the case it came
    // from rather than a shape two rows share.
    let cases: &[(&str, &str)] = &[
        ("a sentence the caller applied", "reconfigured by the caller"),
        ("the shortest description there is", "x"),
        (
            "a description at the upper bound of its shape",
            max_description.as_str(),
        ),
        ("an empty description, which clears the stored one", ""),
    ];

    for (case, description) in cases {
        let emulator = emulator();
        let api_id = create_api(
            &emulator,
            case,
            &json!({
                "name": "managed-stage-update",
                "protocolType": "HTTP",
                "target": "https://example.com/upstream"
            }),
        )
        .await;
        let stage_path = format!("/v2/apis/{api_id}/stages/$default");

        let (status, body) = call(&emulator, "DELETE", &stage_path, None).await;
        assert_eq!(
            status, 204,
            "case {case:?}: expected 204 deleting the managed $default stage, got {status} \
             {body}"
        );

        let (status, patched) = call(
            &emulator,
            "PATCH",
            &stage_path,
            Some(json!({ "description": description })),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from UpdateStage on the managed stage, got {status} \
             {patched}"
        );

        let (status, stage) = call(&emulator, "GET", &stage_path, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetStage for the managed stage, got {status} \
             {stage}"
        );
        assert_eq!(
            stage.get("stageName"),
            Some(&json!("$default")),
            "case {case:?}: expected the managed stage to keep its name, got {stage}"
        );
        assert_eq!(
            stage.get("apiGatewayManaged"),
            Some(&json!(true)),
            "case {case:?}: expected the stage to still be API-Gateway-managed, got {stage}"
        );
        assert_eq!(
            stage.get("autoDeploy"),
            Some(&json!(true)),
            "case {case:?}: expected the managed stage to still auto-deploy, got {stage}"
        );
        let expected_description = (!description.is_empty()).then(|| json!(description));
        assert_eq!(
            stage.get("description"),
            expected_description.as_ref(),
            "case {case:?}: expected GetStage to report the patched description, got {stage}"
        );
        // Every map member of a stage nobody configured is reported EMPTY rather than left
        // out, and the route settings a stage of an HTTP api carries are the service's own.
        assert_eq!(
            stage.get("routeSettings"),
            Some(&json!({})),
            "case {case:?}: expected empty routeSettings, got {stage}"
        );
        assert_eq!(
            stage.get("stageVariables"),
            Some(&json!({})),
            "case {case:?}: expected empty stageVariables, got {stage}"
        );
        assert_eq!(
            stage.get("tags"),
            Some(&json!({})),
            "case {case:?}: expected empty tags, got {stage}"
        );
        assert_eq!(
            stage.get("defaultRouteSettings"),
            Some(&json!({ "detailedMetricsEnabled": false })),
            "case {case:?}: expected the defaultRouteSettings of an unconfigured HTTP stage, \
             got {stage}"
        );
        for member in ["createdDate", "lastUpdatedDate"] {
            assert!(
                stage.get(member).and_then(Value::as_str).is_some(),
                "case {case:?}: expected the managed stage to report {member}, got {stage}"
            );
        }
    }
}

/// Who owns the record is what the rule turns on, not the name or id the delete addresses:
/// a `$default` stage and an integration the CALLER created report no `apiGatewayManaged`
/// member at all, and the very same deletes remove them.
#[tokio::test]
async fn a_child_the_caller_created_is_removed_by_the_delete_that_addresses_it() {
    let emulator = emulator();
    let case = "an api created without quick create";
    let api_id = create_api(
        &emulator,
        case,
        &json!({ "name": "caller-owned-children", "protocolType": "HTTP" }),
    )
    .await;

    let (status, stage) = call(
        &emulator,
        "POST",
        &format!("/v2/apis/{api_id}/stages"),
        Some(json!({ "stageName": "$default", "autoDeploy": true })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateStage, got {status} {stage}"
    );
    let (status, integration) = call(
        &emulator,
        "POST",
        &format!("/v2/apis/{api_id}/integrations"),
        Some(json!({
            "integrationType": "HTTP_PROXY",
            "integrationUri": "https://example.com/caller",
            "integrationMethod": "ANY",
            "payloadFormatVersion": "1.0"
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateIntegration, got {status} {integration}"
    );

    let owned: &[(&str, Value, &str)] = &[
        ("stages", stage, "stageName"),
        ("integrations", integration, "integrationId"),
    ];
    for (collection, created, id_member) in owned {
        assert_eq!(
            created.get("apiGatewayManaged"),
            None,
            "case {case:?}: a {collection} entry the caller created is its own, so it reports \
             no apiGatewayManaged member at all, got {created}"
        );
        let id = as_str(created, id_member);

        let (status, body) = delete_child(&emulator, &api_id, collection, &id).await;
        assert_eq!(
            status, 204,
            "case {case:?}: expected 204 deleting the caller's {collection} entry {id:?}, got \
             {status} {body}"
        );
        let (status, read) = get_child(&emulator, &api_id, collection, &id).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected the caller's {collection} entry {id:?} to be gone, got \
             {status} {read}"
        );
        assert_eq!(
            error_code(&read),
            "NotFoundException",
            "case {case:?}: expected NotFoundException for the removed {collection} entry, got \
             {read}"
        );
        assert!(
            list_children(&emulator, case, &api_id, collection)
                .await
                .is_empty(),
            "case {case:?}: expected the api to list no {collection} entry once the caller's \
             own was removed"
        );
    }
}
