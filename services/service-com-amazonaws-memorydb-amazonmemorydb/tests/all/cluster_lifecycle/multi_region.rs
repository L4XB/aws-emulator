// SPDX-License-Identifier: CC0-1.0

//! Exercise global configuration and regional membership through the Smithy router.
use super::{acl, call, call_signed, error_code, ok, router, REGION};
use serde_json::json;

#[tokio::test]
async fn inheritance_visibility_and_removal_are_consistent() {
    let r = router();
    let input = json!({"MultiRegionClusterNameSuffix":"Rolling", "NodeType":"db.r7g.xlarge",
        "NumShards":2,"TLSEnabled":true,"Tags":[{"Key":"scope","Value":"shared"}]});
    let created = ok(&r, "CreateMultiRegionCluster", &input, "global").await;
    let group = &created["MultiRegionCluster"];
    let name = group["MultiRegionClusterName"].as_str().unwrap();
    assert!(name.ends_with("-rolling"));
    let tags = ok(
        &r,
        "ListTags",
        &json!({"ResourceArn":group["ARN"]}),
        "global tags",
    )
    .await;
    assert_eq!(tags["TagList"], input["Tags"]);
    let dup = call(&r, "CreateMultiRegionCluster", &input).await;
    assert_eq!(error_code(&dup.1), "MultiRegionClusterAlreadyExistsFault");
    acl(&r, "local-acl").await;
    let mut join = json!({"ClusterName":"first","ACLName":"local-acl",
        "MultiRegionClusterName":name.to_uppercase(),"NodeType":"db.r7g.xlarge"});
    let joined = ok(&r, "CreateCluster", &join, "join").await;
    let c = &joined["Cluster"];
    assert_eq!(c["NumberOfShards"], 2);
    assert_eq!(c["MultiRegionClusterName"], name);
    assert_eq!(c["Engine"], "valkey");
    assert_eq!(c["EngineVersion"], "7.3");
    assert_eq!(c["TLSEnabled"], true);
    let lookup = json!({"MultiRegionClusterName": name});
    let short = ok(&r, "DescribeMultiRegionClusters", &lookup, "summary").await;
    assert!(short["MultiRegionClusters"][0].get("Clusters").is_none());
    let detail = json!({"MultiRegionClusterName":name, "ShowClusterDetails":true});
    let other = call_signed(&r, "us-east-1", "DescribeMultiRegionClusters", &detail).await;
    let members = other.1["MultiRegionClusters"][0]["Clusters"]
        .as_array()
        .unwrap();
    assert_eq!(members.len(), 1);
    assert_eq!(members[0]["Region"], REGION);
    assert_eq!(members[0]["ARN"], c["ARN"]);
    join["ClusterName"] = json!("another");
    let dup = call(&r, "CreateCluster", &join).await;
    assert_eq!(error_code(&dup.1), "InvalidParameterCombinationException");
    let used = call(&r, "DeleteMultiRegionCluster", &lookup).await;
    assert_eq!(error_code(&used.1), "InvalidMultiRegionClusterStateFault");
    let edit = call(
        &r,
        "UpdateCluster",
        &json!({"ClusterName":"first","NodeType":"db.r7g.2xlarge"}),
    )
    .await;
    assert_eq!(error_code(&edit.1), "InvalidParameterCombinationException");
    for body in [
        json!({"ClusterName":"first","MultiRegionClusterName":"another-parent"}),
        json!({"ClusterName":"first"}),
    ] {
        let wrong = call(&r, "DeleteCluster", &body).await;
        assert_eq!(error_code(&wrong.1), "InvalidParameterValueException");
    }
    ok(
        &r,
        "DeleteCluster",
        &json!({"ClusterName":"first","MultiRegionClusterName":name}),
        "leave",
    )
    .await;
    let empty = ok(&r, "DescribeMultiRegionClusters", &detail, "after leave").await;
    assert_eq!(empty["MultiRegionClusters"][0]["Clusters"], json!([]));
    ok(&r, "DeleteMultiRegionCluster", &lookup, "delete").await;
    for op in ["DescribeMultiRegionClusters", "DeleteMultiRegionCluster"] {
        let missing = call(&r, op, &lookup).await;
        assert_eq!(error_code(&missing.1), "MultiRegionClusterNotFoundFault");
    }
    let missing = call(&r, "CreateCluster", &join).await;
    assert_eq!(error_code(&missing.1), "MultiRegionClusterNotFoundFault");
}

#[tokio::test]
async fn rejected_shapes_never_create_partial_members() {
    let r = router();
    let input = json!({"MultiRegionClusterNameSuffix":"topology", "NodeType":"db.r7g.xlarge",
        "NumShards":3,"TLSEnabled":true, "Engine":"valkey", "EngineVersion":"7.3"});
    for (field, val) in [
        ("Engine", json!("redis")),
        ("EngineVersion", json!("7.2")),
        ("NumShards", json!(0)),
        ("NodeType", json!("db.r7g.large")),
        ("NodeType", json!("db.r6g.xlarge")),
    ] {
        let mut bad = input.clone();
        bad[field] = val;
        let err = call(&r, "CreateMultiRegionCluster", &bad).await;
        assert_eq!(error_code(&err.1), "InvalidParameterValueException");
    }
    let created = ok(&r, "CreateMultiRegionCluster", &input, "valid").await;
    let name = &created["MultiRegionCluster"]["MultiRegionClusterName"];
    acl(&r, "local-acl").await;
    let join = json!({"MultiRegionClusterName":name, "ClusterName":"local",
        "ACLName":"local-acl","NodeType":"db.r7g.xlarge","TLSEnabled":true,
        "Engine":"valkey","EngineVersion":"7.3","NumShards":3});
    for (field, val) in [
        ("Engine", json!("redis")),
        ("EngineVersion", json!("7.2")),
        ("NumShards", json!(1)),
        ("NodeType", json!("db.r7g.2xlarge")),
        ("TLSEnabled", json!(false)),
    ] {
        let mut bad = join.clone();
        bad[field] = val;
        let err = call(&r, "CreateCluster", &bad).await;
        assert_eq!(
            error_code(&err.1),
            "InvalidParameterCombinationException",
            "{field}"
        );
    }
    ok(&r, "CreateCluster", &join, "explicit member").await;
}

#[tokio::test]
async fn distinct_regions_can_share_a_parent_but_not_its_other_members() {
    let r = router();
    let created = ok(
        &r,
        "CreateMultiRegionCluster",
        &json!({"MultiRegionClusterNameSuffix":"regional","NodeType":"db.r7g.2xlarge"}),
        "parent",
    )
    .await;
    let name = &created["MultiRegionCluster"]["MultiRegionClusterName"];
    for (region, id) in [(REGION, "west"), ("us-east-1", "east")] {
        let (status, response) = call_signed(
            &r,
            region,
            "CreateCluster",
            &json!({"ClusterName":id,"MultiRegionClusterName":name,
                "ACLName":"open-access","NodeType":"db.r7g.2xlarge"}),
        )
        .await;
        assert_eq!(status, 200, "{response}");
    }
    let groups = ok(
        &r,
        "DescribeMultiRegionClusters",
        &json!({"ShowClusterDetails":true}),
        "both",
    )
    .await;
    let regions: Vec<_> = groups["MultiRegionClusters"][0]["Clusters"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["Region"].as_str().unwrap())
        .collect();
    assert_eq!(regions, vec!["us-east-1", REGION]);
}
