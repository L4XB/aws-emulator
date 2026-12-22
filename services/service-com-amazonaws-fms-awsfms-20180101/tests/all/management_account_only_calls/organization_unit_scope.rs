// SPDX-License-Identifier: CC0-1.0

//! Verify membership through service requests, without seeding compliance records.
//! Scope alone establishes nothing about resource-level conformance.
use super::booted_emulator_gate::organizations as org_request;
use crate::administrator_gated_operations::associate_admin;
use crate::compliance_status::put_policy;
use crate::policy_lifecycle::{call, emulator_with_engine, error_code, ACCOUNT};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::collections::BTreeSet;

async fn setup() -> (MultiServiceRouter, Value) {
    let (mut r, engine) = emulator_with_engine();
    r.register_service(
        service_com_amazonaws_organizations_awsorganizationsv20161128::EmulatedService::new(engine),
    );
    org_request(&r, "CreateOrganization", &json!({"FeatureSet":"ALL"})).await;
    let root = org_request(&r, "ListRoots", &json!({})).await["Roots"][0]["Id"].clone();
    associate_admin(&r).await;
    (r, root)
}

async fn unit(r: &MultiServiceRouter, parent: &Value, name: &str) -> Value {
    org_request(
        r,
        "CreateOrganizationalUnit",
        &json!({"Name":name,"ParentId":parent}),
    )
    .await["OrganizationalUnit"]["Id"]
        .clone()
}

async fn create(r: &MultiServiceRouter, name: &str) -> String {
    org_request(
        r,
        "CreateAccount",
        &json!({"AccountName":name,"Email":format!("{name}@example.invalid")}),
    )
    .await["CreateAccountStatus"]["AccountId"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn transfer(r: &MultiServiceRouter, account: &str, from: &Value, to: &Value) {
    org_request(
        r,
        "MoveAccount",
        &json!({"AccountId":account,"SourceParentId":from,"DestinationParentId":to}),
    )
    .await;
}

async fn scope(r: &MultiServiceRouter, id: &str, expected: &[&str]) {
    let mut found = BTreeSet::new();
    let mut request = json!({"PolicyId":id,"MaxResults":1});
    loop {
        let (status, response) = call(r, "ListComplianceStatus", &request).await;
        assert_eq!(status, 200, "{response}");
        let records = response["PolicyComplianceStatusList"].as_array().unwrap();
        assert!(records.len() <= 1);
        for record in records {
            assert_eq!(record["PolicyId"], id);
            assert!(found.insert(record["MemberAccount"].as_str().unwrap().to_owned()));
        }
        let Some(token) = response["NextToken"].as_str() else {
            break;
        };
        assert!(!records.is_empty() && found.len() <= expected.len());
        request["NextToken"] = json!(token);
    }
    assert_eq!(
        found,
        expected
            .iter()
            .map(|s| s.to_string())
            .collect::<BTreeSet<_>>()
    );
}

async fn readers(r: &MultiServiceRouter, id: &str, account: &str, covered: bool) {
    for (op, request) in [
        (
            "GetComplianceDetail",
            json!({"PolicyId":id,"MemberAccount":account}),
        ),
        (
            "GetProtectionStatus",
            json!({"PolicyId":id,"MemberAccountId":account}),
        ),
    ] {
        let (status, body) = call(r, op, &request).await;
        if covered {
            assert_eq!(status, 200, "{op}: {body}");
        } else {
            assert_eq!(
                (status, error_code(&body)),
                (400, "ResourceNotFoundException".into()),
                "{op}: {body}"
            );
        }
    }
}

#[tokio::test]
async fn nested_membership_is_live_and_moves_reverse_every_scope() {
    let (r, root) = setup().await;
    let selected = unit(&r, &root, "dispatch").await;
    let other = unit(&r, &root, "sibling").await;
    let map = json!({"ORG_UNIT":[selected]});
    let include = crate::protection_status::put_scoped_policy(
        &r,
        "IncludeDispatch",
        "SHIELD_ADVANCED",
        Some(map.clone()),
        None,
    )
    .await;
    let exclude = put_policy(&r, "ExcludeDispatch", None, Some(map)).await;
    scope(&r, &include, &[]).await;
    scope(&r, &exclude, &[ACCOUNT]).await;
    let nested = unit(&r, &selected, "child").await;
    let a = create(&r, "direct").await;
    let b = create(&r, "descendant").await;
    let c = create(&r, "other").await;
    transfer(&r, &a, &root, &selected).await;
    transfer(&r, &b, &root, &nested).await;
    transfer(&r, &c, &root, &other).await;
    scope(&r, &include, &[&a, &b]).await;
    scope(&r, &exclude, &[ACCOUNT, &c]).await;
    readers(&r, &include, &b, true).await;
    readers(&r, &include, &c, false).await;
    transfer(&r, &b, &nested, &other).await;
    transfer(&r, &c, &other, &nested).await;
    scope(&r, &include, &[&a, &c]).await;
    scope(&r, &exclude, &[ACCOUNT, &b]).await;
    readers(&r, &include, &b, false).await;
    readers(&r, &include, &c, true).await;
}

#[tokio::test]
async fn combined_maps_deduplicate_and_cannot_invent_members() {
    let (r, root) = setup().await;
    let parent = unit(&r, &root, "parent").await;
    let leaf = unit(&r, &parent, "child").await;
    let a = create(&r, "nested").await;
    let b = create(&r, "direct").await;
    transfer(&r, &a, &root, &leaf).await;
    let id = put_policy(
        &r,
        "Combined",
        Some(json!({"ORG_UNIT":[parent,leaf],"ACCOUNT":[a,b,"999900001111"]})),
        None,
    )
    .await;
    scope(&r, &id, &[&a, &b]).await;
    let unknown = put_policy(
        &r,
        "Unknown",
        Some(json!({"ORG_UNIT":["ou-abcd-00000000"]})),
        None,
    )
    .await;
    scope(&r, &unknown, &[]).await;
    let (status, ans) = call(&r, "ListMemberAccounts", &json!({})).await;
    assert_eq!(status, 200);
    let members = ans["MemberAccounts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap())
        .collect::<BTreeSet<_>>();
    assert_eq!(members, BTreeSet::from([ACCOUNT, a.as_str(), b.as_str()]));
}

#[tokio::test]
async fn malformed_unit_keys_do_not_silently_change_scope() {
    let (r, _) = setup().await;
    for key in ["IncludeMap", "ExcludeMap"] {
        let mut policy = json!({"PolicyName":"BadUnit","SecurityServicePolicyData":{"Type":"WAFV2","ManagedServiceData":"{}"},
            "ResourceType":"AWS::ElasticLoadBalancingV2::LoadBalancer","RemediationEnabled":false,"ExcludeResourceTags":false});
        policy[key] = json!({"ORGUNIT":["ou-abcd-00000000"]});
        let (status, result) = call(&r, "PutPolicy", &json!({"Policy":policy})).await;
        assert_eq!(status, 400, "{result}");
        assert!(matches!(
            error_code(&result).as_str(),
            "InvalidInputException" | "ValidationException"
        ));
    }
    let (status, ans) = call(&r, "ListPolicies", &json!({})).await;
    assert_eq!(status, 200);
    assert_eq!(ans["PolicyList"], json!([]));
}
