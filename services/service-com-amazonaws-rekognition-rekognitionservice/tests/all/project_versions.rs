// SPDX-License-Identifier: CC0-1.0

//! Verify discovery using the existing project store fixture. No training
//! output is fabricated by either the fixture or the service.
use crate::face_collections::{call, call_in};
use crate::project_policies::{create_project, harness_with_engine, record_model_version};
use serde_json::json;
use service_com_amazonaws_rekognition_rekognitionservice::state;

const READ: &str = "DescribeProjectVersions";
const ITEMS: &str = "ProjectVersionDescriptions";

#[tokio::test]
async fn empty_and_missing_have_different_meanings() {
    let (router, engine) = harness_with_engine();
    let arn = create_project(&router, "train-later").await;
    let sibling = create_project(&router, "train-now").await;
    let recorded = record_model_version(&engine, "train-now", "defects-v1");
    let empty = call(&router, READ, json!({"ProjectArn":arn})).await;
    assert_eq!(empty.status, 200, "{:?}", empty.body);
    assert_eq!(empty.body[ITEMS], json!([]));
    assert!(empty.field("NextToken").is_none());
    let found = call(&router, READ, json!({"ProjectArn":sibling})).await;
    assert_eq!(found.status, 200, "{:?}", found.body);
    let versions = found.list(ITEMS);
    assert_eq!(versions.len(), 1);
    assert_eq!(versions[0]["ProjectVersionArn"], recorded);
    assert_eq!(versions[0]["Feature"], "CUSTOM_LABELS");
    assert!(versions[0]["CreationTimestamp"].is_number());
    assert!(versions[0].get("Status").is_none());
    let absent = call(
        &router,
        READ,
        json!({"ProjectArn":arn.replace("train-later","missing")}),
    )
    .await;
    assert_eq!(absent.error_code(), "ResourceNotFoundException");
    let region = call_in(&router, "eu-west-1", READ, json!({"ProjectArn":arn})).await;
    assert_eq!(region.error_code(), "ResourceNotFoundException");
}

#[tokio::test]
async fn a_page_is_bound_to_the_parent_and_its_selection() {
    let (router, engine) = harness_with_engine();
    let arn = create_project(&router, "defects").await;
    let other = create_project(&router, "other-defects").await;
    let [last, _, first] = {
        let store = state::service_state(&*engine).unwrap();
        let mut store = store.lock();
        let project = store.projects.get_mut("defects").unwrap();
        [("release-a", 1), ("release-b", 2), ("release-c", 3)].map(|(name, delta)| {
            let time = project.creation_timestamp + std::time::Duration::from_secs(delta);
            let arn = state::project_version_arn("us-east-1", "defects", name, time);
            project.versions.insert(
                name.to_string(),
                state::ProjectVersion::new(name.to_string(), arn.clone(), time),
            );
            arn
        })
    };
    record_model_version(&engine, "other-defects", "release-a");
    let query = json!({"ProjectArn":arn,"MaxResults":1,"VersionNames":["release-c","release-a"]});
    let page = call(&router, READ, query.clone()).await;
    assert_eq!(page.status, 200, "{:?}", page.body);
    assert_eq!(page.list(ITEMS).len(), 1);
    assert_eq!(page.body[ITEMS][0]["ProjectVersionArn"], first);
    let token = page.string("NextToken").unwrap();
    let end = call(
        &router,
        READ,
        json!({"ProjectArn":arn,"VersionNames":["release-a","release-c"],"NextToken":token}),
    )
    .await;
    assert_eq!(end.status, 200, "{:?}", end.body);
    assert_eq!(end.list(ITEMS).len(), 1);
    assert_eq!(end.body[ITEMS][0]["ProjectVersionArn"], last);
    assert!(end.field("NextToken").is_none());
    for req in [
        json!({"ProjectArn":other,"NextToken":token,"VersionNames":["release-c","release-a"]}),
        json!({"ProjectArn":arn,"NextToken":token}),
        json!({"ProjectArn":arn,"NextToken":"bad-token"}),
    ] {
        let reply = call(&router, READ, req).await;
        assert_eq!(
            reply.error_code(),
            "InvalidPaginationTokenException",
            "{:?}",
            reply.body
        );
    }
    let subset = call(
        &router,
        READ,
        json!({"ProjectArn":arn,"VersionNames":["missing"]}),
    )
    .await;
    assert_eq!(subset.body[ITEMS], json!([]));
}

#[tokio::test]
async fn describe_preserves_the_project_delete_precondition() {
    let (router, engine) = harness_with_engine();
    let arn = create_project(&router, "preserved").await;
    let version = record_model_version(&engine, "preserved", "inspection");
    let query = json!({"ProjectArn":arn});
    for _ in 0..2 {
        let listed = call(&router, READ, query.clone()).await;
        assert_eq!(listed.body[ITEMS][0]["ProjectVersionArn"], version);
        let refused = call(&router, "DeleteProject", query.clone()).await;
        assert_eq!(refused.error_code(), "ResourceInUseException");
    }
}

#[tokio::test]
async fn default_page_and_modeled_size_bounds() {
    let (router, engine) = harness_with_engine();
    let arn = create_project(&router, "paged").await;
    let expected: std::collections::BTreeSet<_> = (0..101)
        .map(|i| record_model_version(&engine, "paged", &format!("inspection-{i:03}")))
        .collect();
    let page = call(&router, READ, json!({"ProjectArn":arn})).await;
    let token = page.string("NextToken").expect("one more version");
    let last = call(
        &router,
        READ,
        json!({"ProjectArn":arn, "NextToken":token,"MaxResults":100}),
    )
    .await;
    assert_eq!(page.list(ITEMS).len(), 100);
    assert_eq!(last.list(ITEMS).len(), 1);
    assert!(last.field("NextToken").is_none());
    let observed: std::collections::BTreeSet<_> = page
        .list(ITEMS)
        .into_iter()
        .chain(last.list(ITEMS))
        .map(|row| row["ProjectVersionArn"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(observed, expected);
    for size in [0, 101] {
        let reply = call(&router, READ, json!({"ProjectArn":arn,"MaxResults":size})).await;
        assert_eq!(reply.status, 400, "{:?}", reply.body);
        assert!(reply.field(ITEMS).is_none());
    }
}
