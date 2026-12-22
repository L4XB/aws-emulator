// SPDX-License-Identifier: CC0-1.0

//! Observe account creation, reparenting and request history via independent routers.
use super::organization_hierarchy_lifecycle::{
    call, member_router, router_over, standalone_router,
};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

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

async fn create(r: &MultiServiceRouter, name: &str) -> Value {
    ok(
        r,
        "CreateAccount",
        json!({"Email":format!("{name}@example.invalid"),"AccountName":name}),
    )
    .await["CreateAccountStatus"]
        .clone()
}

async fn direct(r: &MultiServiceRouter, parent: &Value) -> Vec<Value> {
    ok(r, "ListAccountsForParent", json!({"ParentId":parent})).await["Accounts"]
        .as_array()
        .unwrap()
        .clone()
}

fn movement(account: &Value, source: &Value, destination: &Value) -> Value {
    json!({"AccountId":account,"SourceParentId":source,"DestinationParentId":destination})
}

#[tokio::test]
async fn membership_calls_require_management() {
    let standalone = standalone_router();
    let member = member_router();
    for (op, body) in [
        (
            "CreateAccount",
            json!({"Email":"team@example.invalid","AccountName":"team"}),
        ),
        (
            "DescribeCreateAccountStatus",
            json!({"CreateAccountRequestId":"car-abcdefgh"}),
        ),
        ("ListCreateAccountStatus", json!({})),
        ("ListAccountsForParent", json!({"ParentId":"r-abcd"})),
        (
            "MoveAccount",
            movement(&json!("111122223333"), &json!("r-abcd"), &json!("r-efgh")),
        ),
    ] {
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
async fn request_status_tracks_success_and_duplicate_without_side_effects() {
    let engine = std::sync::Arc::new(engine::InMemoryEngine::new());
    let writer = router_over(engine.clone());
    let reader = router_over(engine);
    let root = organization(&writer).await;
    let first = create(&writer, "team").await;
    assert_eq!(first["State"], "SUCCEEDED");
    assert_eq!(first["AccountId"].as_str().unwrap().len(), 12);
    let failed = create(&writer, "TEAM").await;
    assert_eq!(failed["State"], "FAILED");
    assert_eq!(failed["FailureReason"], "EMAIL_ALREADY_EXISTS");
    assert_ne!(first["Id"], failed["Id"]);
    assert!(failed["AccountId"].is_null());
    for r in [&first, &failed] {
        assert_eq!(
            ok(
                &reader,
                "DescribeCreateAccountStatus",
                json!({"CreateAccountRequestId":r["Id"]})
            )
            .await["CreateAccountStatus"],
            *r
        );
    }
    refused(
        &reader,
        "DescribeCreateAccountStatus",
        json!({"CreateAccountRequestId":"car-abcdefgh"}),
        "CreateAccountStatusNotFoundException",
    )
    .await;
    assert_eq!(direct(&reader, &root).await.len(), 2);
    assert_eq!(
        ok(
            &reader,
            "ListCreateAccountStatus",
            json!({"States":["FAILED"]})
        )
        .await["CreateAccountStatuses"],
        json!([failed])
    );
    assert_eq!(
        ok(
            &reader,
            "ListCreateAccountStatus",
            json!({"States":["IN_PROGRESS"]})
        )
        .await["CreateAccountStatuses"],
        json!([])
    );
    let page = ok(&reader, "ListCreateAccountStatus", json!({"MaxResults":1})).await;
    assert_eq!(page["CreateAccountStatuses"], json!([failed]));
    assert!(page["NextToken"].is_string());
    refused(
        &reader,
        "ListCreateAccountStatus",
        json!({"NextToken":page["NextToken"],"States":["SUCCEEDED"]}),
        "InvalidInputException",
    )
    .await;
    let end = ok(
        &reader,
        "ListCreateAccountStatus",
        json!({"NextToken":page["NextToken"]}),
    )
    .await;
    assert_eq!(end["CreateAccountStatuses"], json!([first]));
    assert!(end["NextToken"].is_null());
}

#[tokio::test]
async fn direct_parent_and_full_path_follow_every_move() {
    let engine = std::sync::Arc::new(engine::InMemoryEngine::new());
    let writer = router_over(engine.clone());
    let reader = router_over(engine);
    let root = organization(&writer).await;
    let branch = ou(&writer, &root, "logistics").await;
    let leaf = ou(&writer, &branch, "inbound").await;
    let other = ou(&writer, &root, "engineering").await;
    let id = create(&writer, "review").await["AccountId"].clone();
    let separate = create(&writer, "other").await["AccountId"].clone();
    let org = ok(&reader, "DescribeOrganization", json!({})).await["Organization"]["Id"].clone();
    let mut previous = root.clone();
    for (next, path) in [
        (&leaf, vec![&root, &branch, &leaf]),
        (&other, vec![&root, &other]),
        (&root, vec![&root]),
    ] {
        ok(&writer, "MoveAccount", movement(&id, &previous, next)).await;
        assert!(direct(&reader, &previous)
            .await
            .iter()
            .all(|a| a["Id"] != id));
        assert!(direct(&reader, &branch).await.is_empty());
        let parents = ok(&reader, "ListParents", json!({"ChildId":id})).await;
        assert_eq!(parents["Parents"].as_array().unwrap().len(), 1);
        assert_eq!(parents["Parents"][0]["Id"], *next);
        let account =
            ok(&reader, "DescribeAccount", json!({"AccountId":id})).await["Account"].clone();
        let segments = std::iter::once(&org)
            .chain(path)
            .chain([&id])
            .map(|v| v.as_str().unwrap())
            .collect::<Vec<_>>()
            .join("/");
        assert_eq!(account["Paths"], json!([format!("{segments}/")]));
        let listed = direct(&reader, next).await;
        assert_eq!(
            listed.iter().filter(|a| a["Id"] == id).collect::<Vec<_>>(),
            vec![&account]
        );
        assert!(direct(&reader, &root)
            .await
            .iter()
            .any(|a| a["Id"] == separate));
        previous = next.clone();
    }
}

#[tokio::test]
async fn stale_or_invalid_moves_do_not_mutate_either_side() {
    let r = standalone_router();
    let root = organization(&r).await;
    let management = direct(&r, &root).await[0]["Id"].clone();
    let dest = ou(&r, &root, "dest").await;
    let other = ou(&r, &root, "outside").await;
    let id = create(&r, "incoming").await["AccountId"].clone();
    let before = direct(&r, &root).await;
    let unknown = json!("ou-abcd-00000000");
    for (account, source, target, code) in [
        (&id, &root, &root, "DuplicateAccountException"),
        (&id, &other, &dest, "AccountNotFoundException"),
        (&id, &unknown, &dest, "SourceParentNotFoundException"),
        (&id, &root, &unknown, "DestinationParentNotFoundException"),
        (&management, &root, &dest, "InvalidInputException"),
        (
            &json!("999900001111"),
            &root,
            &dest,
            "AccountNotFoundException",
        ),
    ] {
        refused(&r, "MoveAccount", movement(account, source, target), code).await;
        assert_eq!(direct(&r, &root).await, before);
        assert!(direct(&r, &dest).await.is_empty());
        assert!(direct(&r, &other).await.is_empty());
    }
    refused(
        &r,
        "ListAccountsForParent",
        json!({"ParentId":unknown}),
        "ParentNotFoundException",
    )
    .await;
}

#[tokio::test]
async fn paginated_roster_is_scoped_and_unsupported_options_create_nothing() {
    let r = standalone_router();
    let root = organization(&r).await;
    let child = ou(&r, &root, "dest").await;
    let response = call(
        &r,
        "CreateAccount",
        &json!({"AccountName":"unused","Email":"unused@example.invalid","RoleName":"custom"}),
    )
    .await;
    assert_eq!(response.status, 501);
    assert_eq!(direct(&r, &root).await.len(), 1);
    assert_eq!(
        ok(&r, "ListCreateAccountStatus", json!({})).await["CreateAccountStatuses"],
        json!([])
    );
    create(&r, "red").await;
    create(&r, "blue").await;
    let all = direct(&r, &root).await;
    assert_eq!(all.len(), 3);
    let first = ok(
        &r,
        "ListAccountsForParent",
        json!({"ParentId":root,"MaxResults":1}),
    )
    .await;
    assert_eq!(first["Accounts"], json!([all[0]]));
    assert!(first["NextToken"].is_string());
    refused(
        &r,
        "ListAccountsForParent",
        json!({"ParentId":child,"NextToken":first["NextToken"]}),
        "InvalidInputException",
    )
    .await;
    let final_page = ok(
        &r,
        "ListAccountsForParent",
        json!({"ParentId":root,"NextToken":first["NextToken"]}),
    )
    .await;
    assert_eq!(final_page["Accounts"], json!([all[1], all[2]]));
    assert!(final_page["NextToken"].is_null());
}
