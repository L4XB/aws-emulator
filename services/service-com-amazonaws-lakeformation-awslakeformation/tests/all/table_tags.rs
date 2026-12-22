// SPDX-License-Identifier: CC0-1.0

//! Dispatch against the real Glue and Lake Formation handlers in one engine.
use super::glue_catalog::{account_catalog, create_table, emulator_with_catalog, lake_formation};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

fn table(name: &str) -> Value {
    json!({"Table":{"DatabaseName":"logs","Name":name}})
}

fn tag(k: &str, v: &str) -> Value {
    json!({"TagKey":k,"TagValues":[v]})
}

async fn ok(router: &MultiServiceRouter, op: &str, input: Value) -> Value {
    let (status, body) = lake_formation(router, op, &input).await;
    assert_eq!(status, 200, "{op}: {body}");
    body
}

async fn fixture() -> MultiServiceRouter {
    let router = emulator_with_catalog(&[("logs", &["a", "b", "c"])]).await;
    for (key, values) in [("team", ["green", "blue"]), ("stage", ["open", "closed"])] {
        ok(
            &router,
            "CreateLFTag",
            json!({"TagKey":key,"TagValues":values}),
        )
        .await;
    }
    router
}

async fn attach(router: &MultiServiceRouter, name: &str, team: &str, stage: &str) {
    let out = ok(
        router,
        "AddLFTagsToResource",
        json!({"Resource":table(name),"LFTags":[tag("team",team),tag("stage",stage)]}),
    )
    .await;
    assert_eq!(out["Failures"], json!([]));
}

#[tokio::test]
async fn conjunction_reclassification_and_removal() {
    let r = fixture().await;
    attach(&r, "A", "green", "open").await;
    attach(&r, "b", "green", "closed").await;
    attach(&r, "c", "blue", "open").await;
    let q = json!({"Expression":[tag("team","green"),tag("stage","open")]});
    let found = ok(&r, "SearchTablesByLFTags", q.clone()).await;
    assert_eq!(found["TableList"].as_array().unwrap().len(), 1);
    let row = &found["TableList"][0];
    assert_eq!(
        row["Table"],
        json!({"CatalogId":account_catalog(),"DatabaseName":"logs","Name":"a"})
    );
    let read = json!({"Resource":table("a"),"ShowAssignedLFTags":true});
    let tags = ok(&r, "GetResourceLFTags", read.clone()).await;
    assert_eq!(tags["LFTagsOnTable"], row["LFTagsOnTable"]);
    assert_eq!(tags["LFTagsOnTable"].as_array().unwrap().len(), 2);
    attach(&r, "a", "green", "closed").await;
    assert_eq!(
        ok(&r, "SearchTablesByLFTags", q.clone()).await["TableList"],
        json!([])
    );
    attach(&r, "a", "green", "open").await;
    let remove = json!({"Resource":table("a"),"LFTags":[tag("stage","open")]});
    ok(&r, "RemoveLFTagsFromResource", remove).await;
    assert_eq!(
        ok(&r, "GetResourceLFTags", read).await["LFTagsOnTable"],
        json!([{"CatalogId":account_catalog(),"TagKey":"team","TagValues":["green"]}])
    );
    assert_eq!(
        ok(&r, "SearchTablesByLFTags", q).await["TableList"],
        json!([])
    );
}

#[tokio::test]
async fn paged_values_are_alternatives_and_cursors_are_scoped() {
    let r = fixture().await;
    attach(&r, "c", "blue", "open").await;
    attach(&r, "a", "green", "open").await;
    let mut q =
        json!({"Expression":[{"TagKey":"team","TagValues":["blue","green"]}],"MaxResults":1});
    let first = ok(&r, "SearchTablesByLFTags", q.clone()).await;
    assert_eq!(first["TableList"][0]["Table"]["Name"], "a");
    assert!(first["NextToken"].is_string());
    q["NextToken"] = first["NextToken"].clone();
    let last = ok(&r, "SearchTablesByLFTags", q.clone()).await;
    assert_eq!(last["TableList"][0]["Table"]["Name"], "c");
    assert!(last.get("NextToken").is_none());
    q["Expression"][0] = tag("team", "green");
    assert_eq!(lake_formation(&r, "SearchTablesByLFTags", &q).await.0, 400);
    q["NextToken"] = json!("bogus");
    assert_eq!(lake_formation(&r, "SearchTablesByLFTags", &q).await.0, 400);
}

#[tokio::test]
async fn missing_or_unsupported_objects_cannot_receive_tags() {
    let r = fixture().await;
    for (resource, status) in [
        (table("absent"), 400),
        (
            json!({"Table":{"DatabaseName":"logs","TableWildcard":{}}}),
            400,
        ),
        (
            json!({"Table":{"CatalogId":"111111111111","DatabaseName":"logs","Name":"a"}}),
            400,
        ),
        (json!({"Database":{"Name":"logs"}}), 501),
    ] {
        let input = json!({"Resource":resource,"LFTags":[tag("team","green")]});
        assert_eq!(
            lake_formation(&r, "AddLFTagsToResource", &input).await.0,
            status
        );
    }
    let input = json!({"Resource":table("a"),"LFTags":[tag("team","green"),tag("team","blue")]});
    assert_eq!(
        lake_formation(&r, "AddLFTagsToResource", &input).await.0,
        400
    );
    let input =
        json!({"Resource":table("a"),"LFTags":[{"TagKey":"team","TagValues":["green","blue"]}]});
    assert_eq!(
        lake_formation(&r, "AddLFTagsToResource", &input).await.0,
        400
    );
    let input = json!({"Resource":table("a"),"LFTags":[tag("team","green"),tag("stage","typo")]});
    let out = ok(&r, "AddLFTagsToResource", input).await;
    assert_eq!(out["Failures"].as_array().unwrap().len(), 1);
    assert_eq!(out["Failures"][0]["LFTag"]["TagKey"], "stage");
    let tags = ok(&r, "GetResourceLFTags", json!({"Resource":table("a")})).await;
    assert_eq!(tags["LFTagsOnTable"].as_array().unwrap().len(), 1);
    assert_eq!(tags["LFTagsOnTable"][0]["TagKey"], "team");
}

#[tokio::test]
async fn removing_values_and_recreating_definitions_cannot_revive_assignments() {
    let r = fixture().await;
    attach(&r, "a", "green", "open").await;
    ok(&r, "DeleteLFTag", json!({"TagKey":"team"})).await;
    ok(
        &r,
        "CreateLFTag",
        json!({"TagKey":"team","TagValues":["green"]}),
    )
    .await;
    ok(
        &r,
        "UpdateLFTag",
        json!({"TagKey":"stage","TagValuesToDelete":["open"]}),
    )
    .await;
    ok(
        &r,
        "UpdateLFTag",
        json!({"TagKey":"stage","TagValuesToAdd":["open"]}),
    )
    .await;
    let out = ok(&r, "GetResourceLFTags", json!({"Resource":table("a")})).await;
    assert!(out.get("LFTagsOnTable").is_none());
}

#[tokio::test]
async fn an_identically_named_replacement_is_a_new_table() {
    let r = fixture().await;
    attach(&r, "a", "green", "open").await;
    let request = http::Request::builder()
        .method("POST")
        .uri("https://glue.us-east-1.amazonaws.com/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", "AWSGlue.DeleteTable")
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 \
             Credential=AKIDEXAMPLE/20260101/us-east-1/glue/aws4_request, \
             SignedHeaders=host, Signature=0000",
        )
        .body(bytes::Bytes::from_static(
            br#"{"DatabaseName":"logs","Name":"a"}"#,
        ))
        .unwrap();
    let deleted = r.dispatch(request).await;
    assert_eq!(deleted.status().as_u16(), 200, "{deleted:?}");
    let q = json!({"Expression":[tag("team","green")]});
    assert_eq!(
        ok(&r, "SearchTablesByLFTags", q.clone()).await["TableList"],
        json!([])
    );
    create_table(&r, "logs", "a").await;
    assert_eq!(
        ok(&r, "SearchTablesByLFTags", q).await["TableList"],
        json!([])
    );
    assert!(ok(&r, "GetResourceLFTags", json!({"Resource":table("a")}))
        .await
        .get("LFTagsOnTable")
        .is_none());
}
