// SPDX-License-Identifier: CC0-1.0

//! Observe the direct attachment graph across two callers sharing the real engine.
use super::organization_hierarchy_lifecycle::{
    call, member_router, router_over, standalone_router,
};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

const SCP: &str = "SERVICE_CONTROL_POLICY";
const RCP: &str = "RESOURCE_CONTROL_POLICY";

async fn ok(r: &MultiServiceRouter, op: &str, input: Value) -> Value {
    let a = call(r, op, &input).await;
    assert_eq!(a.status, 200, "{op}: {:?}", a.body);
    a.body
}

async fn refused(r: &MultiServiceRouter, op: &str, input: Value, code: &str) {
    let a = call(r, op, &input).await;
    assert!(a.is(code), "{op}: {:?} {code}", a.body);
}

async fn organization(r: &MultiServiceRouter) -> Value {
    ok(r, "CreateOrganization", json!({"FeatureSet":"ALL"})).await;
    ok(r, "ListRoots", json!({})).await["Roots"][0]["Id"].clone()
}

async fn ou(r: &MultiServiceRouter, parent: &Value, name: &str) -> Value {
    ok(
        r,
        "CreateOrganizationalUnit",
        json!({"ParentId":parent,"Name":name}),
    )
    .await["OrganizationalUnit"]["Id"]
        .clone()
}

fn policy(kind: &str, name: &str) -> Value {
    let mut statement = json!({"Effect":"Deny","Action":"s3:PutObject","Resource":"*"});
    if kind == RCP {
        statement["Principal"] = json!("*");
    }
    let content = json!({"Version":"2012-10-17","Statement":[statement]}).to_string();
    json!({"Name":name,"Description":"test policy","Content":content,"Type":kind})
}

#[tokio::test]
async fn control_plane_and_parent_reads_require_membership_and_management() {
    let cases = [
        ("CreatePolicy", policy(SCP, "test")),
        ("DescribePolicy", json!({"PolicyId":"p-abcdefgh"})),
        ("ListPolicies", json!({"Filter":SCP})),
        (
            "ListPoliciesForTarget",
            json!({"Filter":SCP,"TargetId":"r-abcd"}),
        ),
        ("ListTargetsForPolicy", json!({"PolicyId":"p-abcdefgh"})),
        (
            "AttachPolicy",
            json!({"PolicyId":"p-abcdefgh","TargetId":"r-abcd"}),
        ),
        (
            "DetachPolicy",
            json!({"PolicyId":"p-abcdefgh","TargetId":"r-abcd"}),
        ),
        ("UpdatePolicy", json!({"PolicyId":"p-abcdefgh","Name":"x"})),
        ("DeletePolicy", json!({"PolicyId":"p-abcdefgh"})),
        (
            "EnablePolicyType",
            json!({"RootId":"r-abcd","PolicyType":RCP}),
        ),
        ("ListParents", json!({"ChildId":"ou-abcd-12345678"})),
    ];
    let standalone = standalone_router();
    let member = member_router();
    for (op, body) in cases {
        refused(
            &standalone,
            op,
            body.clone(),
            "AWSOrganizationsNotInUseException",
        )
        .await;
        refused(&member, op, body, "AccessDeniedException").await;
    }
}

#[tokio::test]
async fn read_both_directions_without_conflating_inherited_and_direct_policy() {
    let engine = std::sync::Arc::new(engine::InMemoryEngine::new());
    let writer = router_over(engine.clone());
    let r = router_over(engine);
    let root = organization(&writer).await;
    let a = ou(&writer, &root, "alpha").await;
    let b = ou(&writer, &root, "beta").await;
    let child = ou(&writer, &a, "child").await;
    let parents = ok(&r, "ListParents", json!({"ChildId":child})).await;
    assert_eq!(
        parents["Parents"],
        json!([{"Id":a,"Type":"ORGANIZATIONAL_UNIT"}])
    );
    let input = policy(SCP, "Guard");
    let made = ok(&writer, "CreatePolicy", input.clone()).await;
    let id = &made["Policy"]["PolicySummary"]["Id"];
    assert_eq!(made["Policy"]["Content"], input["Content"]);
    assert_eq!(made["Policy"]["PolicySummary"]["AwsManaged"], false);
    let link = json!({"PolicyId":id,"TargetId":a});
    let key = json!({"PolicyId":id});
    ok(&writer, "AttachPolicy", link.clone()).await;
    refused(
        &writer,
        "AttachPolicy",
        link.clone(),
        "DuplicatePolicyAttachmentException",
    )
    .await;
    refused(&writer, "DeletePolicy", key.clone(), "PolicyInUseException").await;
    let reverse = ok(&r, "ListTargetsForPolicy", key.clone()).await;
    assert_eq!(reverse["Targets"].as_array().unwrap().len(), 1);
    assert_eq!(reverse["Targets"][0]["TargetId"], a);
    for target in [&root, &a, &child, &b] {
        let answer = ok(
            &r,
            "ListPoliciesForTarget",
            json!({"TargetId":target,"Filter":SCP}),
        )
        .await;
        let entries = answer["Policies"].as_array().unwrap();
        assert_eq!(entries.iter().any(|e| e["Id"] == *id), target == &a);
        assert!(entries.iter().any(|e| e["Id"] == "p-FullAWSAccess"));
    }
    let change = json!({"PolicyId":id,"Description":"updated"});
    ok(&writer, "UpdatePolicy", change).await;
    let stored = ok(&r, "DescribePolicy", key.clone()).await;
    assert_eq!(stored["Policy"]["PolicySummary"]["Description"], "updated");
    assert_eq!(stored["Policy"]["Content"], input["Content"]);
    ok(&writer, "DetachPolicy", link.clone()).await;
    refused(&writer, "DetachPolicy", link, "PolicyNotAttachedException").await;
    ok(&writer, "DeletePolicy", key.clone()).await;
    refused(&r, "DescribePolicy", key, "PolicyNotFoundException").await;
}

#[tokio::test]
async fn rcp_needs_enablement_and_has_an_immutable_default() {
    let r = standalone_router();
    let root = organization(&r).await;
    let a = ou(&r, &root, "alpha").await;
    let made = ok(&r, "CreatePolicy", policy(RCP, "Guard")).await;
    let id = &made["Policy"]["PolicySummary"]["Id"];
    let link = json!({"PolicyId":id,"TargetId":a});
    refused(
        &r,
        "AttachPolicy",
        link.clone(),
        "PolicyTypeNotEnabledException",
    )
    .await;
    let toggle = json!({"RootId":root,"PolicyType":RCP});
    ok(&r, "EnablePolicyType", toggle.clone()).await;
    refused(
        &r,
        "EnablePolicyType",
        toggle,
        "PolicyTypeAlreadyEnabledException",
    )
    .await;
    let b = ou(&r, &root, "beta").await;
    ok(&r, "AttachPolicy", link).await;
    for target in [&root, &a, &b] {
        let answer = ok(
            &r,
            "ListPoliciesForTarget",
            json!({"TargetId":target,"Filter":RCP}),
        )
        .await;
        let policies = answer["Policies"].as_array().unwrap();
        assert!(policies
            .iter()
            .any(|p| p["Id"] == "p-RCPFullAWSAccess" && p["AwsManaged"] == true));
        assert_eq!(policies.len(), if target == &a { 2 } else { 1 });
    }
    refused(
        &r,
        "DetachPolicy",
        json!({"PolicyId":"p-RCPFullAWSAccess","TargetId":a}),
        "InvalidInputException",
    )
    .await;
    refused(
        &r,
        "DetachPolicy",
        json!({"PolicyId":"p-FullAWSAccess","TargetId":a}),
        "ConstraintViolationException",
    )
    .await;
    ok(
        &r,
        "DeleteOrganizationalUnit",
        json!({"OrganizationalUnitId":a}),
    )
    .await;
    assert_eq!(
        ok(&r, "ListTargetsForPolicy", json!({"PolicyId":id})).await["Targets"],
        json!([])
    );
}

#[tokio::test]
async fn invalid_updates_are_atomic_and_tokens_cannot_move_across_targets() {
    let r = standalone_router();
    let root = organization(&r).await;
    let a = ou(&r, &root, "alpha").await;
    let mut bad = policy(RCP, "wrong");
    bad["Content"] = policy(SCP, "wrong")["Content"].clone();
    refused(&r, "CreatePolicy", bad, "MalformedPolicyDocumentException").await;
    let input = policy(SCP, "Guard");
    let made = ok(&r, "CreatePolicy", input.clone()).await;
    refused(&r, "CreatePolicy", input, "DuplicatePolicyException").await;
    let id = &made["Policy"]["PolicySummary"]["Id"];
    refused(
        &r,
        "UpdatePolicy",
        json!({"PolicyId":id,"Name":"oops","Content":"{"}),
        "MalformedPolicyDocumentException",
    )
    .await;
    assert_eq!(ok(&r, "DescribePolicy", json!({"PolicyId":id})).await, made);
    refused(
        &r,
        "AttachPolicy",
        json!({"PolicyId":id,"TargetId":"ou-abcd-77777777"}),
        "TargetNotFoundException",
    )
    .await;
    for t in [&a, &root] {
        ok(&r, "AttachPolicy", json!({"PolicyId":id,"TargetId":t})).await;
    }
    let mut req = json!({"TargetId":a,"Filter":SCP,"MaxResults":1});
    let page = ok(&r, "ListPoliciesForTarget", req.clone()).await;
    assert!(page["NextToken"].is_string());
    req["NextToken"] = page["NextToken"].clone();
    let last = ok(&r, "ListPoliciesForTarget", req.clone()).await;
    assert_ne!(last["Policies"], page["Policies"]);
    assert!(last.get("NextToken").is_none());
    req["TargetId"] = root;
    refused(&r, "ListPoliciesForTarget", req, "InvalidInputException").await;
}

#[tokio::test]
async fn policy_quota_includes_the_default_and_records_are_scoped_to_one_organization() {
    let r = standalone_router();
    let root = organization(&r).await;
    ok(
        &r,
        "EnablePolicyType",
        json!({"RootId":root,"PolicyType":RCP}),
    )
    .await;
    for i in 0..5 {
        let doc = ok(&r, "CreatePolicy", policy(RCP, &format!("Guard{i}"))).await;
        let key = json!({"PolicyId":doc["Policy"]["PolicySummary"]["Id"],"TargetId":root});
        if i == 4 {
            refused(&r, "AttachPolicy", key, "ConstraintViolationException").await;
        } else {
            ok(&r, "AttachPolicy", key).await;
        }
    }
    let count = ok(
        &r,
        "ListPoliciesForTarget",
        json!({"Filter":RCP,"TargetId":root}),
    )
    .await;
    assert_eq!(count["Policies"].as_array().unwrap().len(), 5);
    ok(&r, "DeleteOrganization", json!({})).await;
    let replacement = organization(&r).await;
    assert_ne!(root, replacement);
    assert_eq!(
        ok(&r, "ListPolicies", json!({"Filter":RCP})).await["Policies"],
        json!([])
    );
}
