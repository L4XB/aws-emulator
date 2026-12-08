// SPDX-License-Identifier: CC0-1.0

//! WHETHER A WORKSPACE RECORD CAN REACH THE STORE `CUSTOMER_MANAGED` AND HOLDING NO IAM
//! ROLE, end to end over HTTP.
//!
//! Every assertion goes through the router, so each case exercises routing,
//! deserialization, the handler, the persisted state and serialization — the same path a
//! client takes.
//!
//! THE RULE UNDER TEST: `workspaceRoleArn` states the condition as one on the RECORD — "If
//! this workspace has `permissionType` `CUSTOMER_MANAGED`, then this role is required"
//! (`smithy_query(query="doc",shape="UpdateWorkspaceRequest",member="workspaceRoleArn")`) —
//! and `permissionType` states it from the call's side, that a create through this API
//! "must also specify a `workspaceRoleArn` for a role that you will manage for the
//! workspace"
//! (`smithy_query(query="doc",shape="CreateWorkspaceRequest",member="permissionType")`). So
//! EVERY writer of a workspace judges the pair against the permission type and the role its
//! own request leaves behind — the ones it sets, or the ones already stored — refuses a
//! request whose record the condition rules out with 400 `ValidationException` naming
//! `workspaceRoleArn`, and writes nothing. A customer-managed workspace holding no role
//! therefore never reaches the store for a read to report, whichever call was made.
//!
//! The tables span what the rule generalises over: WHICH writer is called (the create and
//! the update), where the deciding values come from (the request, or what an earlier call
//! stored), the other members the request carries (the account access type and the
//! organizational units that type needs, the Organizations role name, a name, a
//! description, tags, a client token, both authentication providers, a pinned Grafana
//! version), and the value the role carries (an ordinary role ARN and both published bounds
//! of `IamRoleArn`'s own `@length(min: 1, max: 2048)`).
//!
//! It is a CHILD module of `workspace_refusal_messages` rather than a suite of its own so
//! that it shares that suite's `emulator`, `call` and `Answer`, and reads a refusal the
//! same way as the sibling conditions do.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::{
    active_workspace, at, call, create, customer_managed_create, describe, emulator,
    service_managed_create, service_managed_with_role_create, update, workspace_of, Answer,
    CREATED_ROLE, CUSTOMER_MANAGED, FIELD_VALIDATION_FAILED, ORGANIZATION_ROLE, SERVICE_MANAGED,
    UPDATED_ROLE,
};

/// The modelled refusal of a member value, and the status its `@httpError` publishes.
const VALIDATION_EXCEPTION: &str = "ValidationException";
const VALIDATION_STATUS: u16 = 400;

/// The member whose condition is under test, as the wire spells it.
const MEMBER: &str = "workspaceRoleArn";

/// `IamRoleArn` is `@length(min: 1, max: 2048)` with no pattern
/// (`smithy_query(query="shape",shape="IamRoleArn")`), so the shortest and the longest value
/// the member admits are both roles the condition must be satisfied by like any other.
const SHORTEST_ROLE: &str = "r";
const LONGEST_ROLE_LENGTH: usize = 2048;

/// An organizational unit id, for the creates whose `accountAccessType` is `ORGANIZATION`:
/// `OrganizationalUnitList` holds plain strings.
const ORGANIZATIONAL_UNIT: &str = "ou-1234-abcdefgh";

fn longest_role() -> String {
    "r".repeat(LONGEST_ROLE_LENGTH)
}

/// How many workspaces the account holds, read through `ListWorkspaces` — the store itself,
/// so a refused create is shown to have minted nothing.
async fn workspace_count(router: &MultiServiceRouter) -> usize {
    let listed = call(router, "GET", "/workspaces", None).await;
    assert_eq!(
        listed.status, 200,
        "the listing must answer HTTP 200, got {} with {:?}",
        listed.status, listed.body
    );
    listed.body["workspaces"]
        .as_array()
        .map(Vec::len)
        .unwrap_or_default()
}

/// THE RULE, asserted on one refusal: 400 `ValidationException`, classified as a member
/// failure and naming the member at fault in both the message and `fieldList`, with the
/// condition's permission type stated.
fn assert_refuses_the_member(case: &str, answer: &Answer) {
    assert_eq!(
        answer.status, VALIDATION_STATUS,
        "case {case:?}: expected HTTP {VALIDATION_STATUS}, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code(),
        VALIDATION_EXCEPTION,
        "case {case:?}: expected {VALIDATION_EXCEPTION}, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.body["reason"].as_str().unwrap_or_default(),
        FIELD_VALIDATION_FAILED,
        "case {case:?}: expected reason {FIELD_VALIDATION_FAILED}, got {:?}",
        answer.body
    );
    let named: Vec<String> = answer.body["fieldList"]
        .as_array()
        .map(|fields| {
            fields
                .iter()
                .map(|field| field["name"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default();
    assert!(
        named.iter().any(|name| name == MEMBER),
        "case {case:?}: the refusal must name {MEMBER} in its fieldList, got {named:?}"
    );
    assert!(
        answer.message().contains(MEMBER) && answer.message().contains(CUSTOMER_MANAGED),
        "case {case:?}: the message must state the condition on {MEMBER} and \
         {CUSTOMER_MANAGED}, got {:?}",
        answer.message()
    );
}

/// The creates that would mint a customer-managed workspace holding no role: the record the
/// condition rules out, reached through the create.
fn creates_the_condition_rules_out() -> Vec<(&'static str, Value)> {
    vec![
        (
            "the smallest create the model admits, carrying no role",
            json!({
                "accountAccessType": "CURRENT_ACCOUNT",
                "permissionType": CUSTOMER_MANAGED,
                "authenticationProviders": ["AWS_SSO"],
            }),
        ),
        (
            "organization account access with the organizational units that type needs",
            json!({
                "accountAccessType": "ORGANIZATION",
                "permissionType": CUSTOMER_MANAGED,
                "authenticationProviders": ["SAML"],
                "workspaceOrganizationalUnits": [ORGANIZATIONAL_UNIT],
            }),
        ),
        (
            // The Organizations role name is a member only a customer-managed record
            // admits, so the request satisfies that condition and still breaks this one.
            "beside the Organizations role name, which is a different member entirely",
            json!({
                "accountAccessType": "CURRENT_ACCOUNT",
                "permissionType": CUSTOMER_MANAGED,
                "authenticationProviders": ["AWS_SSO", "SAML"],
                "organizationRoleName": ORGANIZATION_ROLE,
            }),
        ),
        (
            "beside members no condition mentions: a name, a description and tags",
            json!({
                "accountAccessType": "CURRENT_ACCOUNT",
                "permissionType": CUSTOMER_MANAGED,
                "authenticationProviders": ["AWS_SSO"],
                "workspaceName": "customer-managed-without-a-role",
                "workspaceDescription": "the combination the condition rules out",
                "tags": {"team": "observability"},
            }),
        ),
        (
            "beside a pinned Grafana version and an address type",
            json!({
                "accountAccessType": "CURRENT_ACCOUNT",
                "permissionType": CUSTOMER_MANAGED,
                "authenticationProviders": ["SAML"],
                "grafanaVersion": "9.4",
                "ipAddressType": "DualStack",
            }),
        ),
    ]
}

/// THE RULE on the create: a request that would mint a customer-managed workspace holding
/// no role is refused, and mints nothing.
#[tokio::test]
async fn create_workspace_refuses_a_customer_managed_workspace_with_no_role() {
    let router = emulator();
    for (case, request) in creates_the_condition_rules_out() {
        let held_before = workspace_count(&router).await;

        let refused = create(&router, request).await;
        assert_refuses_the_member(case, &refused);

        // Nothing is minted for a refused create: the store holds what it held, so no read
        // can report the record the condition rules out.
        let held_after = workspace_count(&router).await;
        assert_eq!(
            held_after, held_before,
            "case {case:?}: a refused create must mint nothing, the account went from \
             {held_before} to {held_after} workspaces"
        );
    }
}

/// The creates the condition admits, each with the `workspaceRoleArn` a read of the record
/// must report afterwards (`None` for the ones that carry no role).
fn creates_the_condition_admits() -> Vec<(&'static str, Value, Option<String>)> {
    vec![
        (
            "a customer-managed workspace carrying the role the condition requires",
            customer_managed_create(),
            Some(CREATED_ROLE.to_string()),
        ),
        (
            "a customer-managed workspace carrying the shortest role the member admits",
            json!({
                "accountAccessType": "CURRENT_ACCOUNT",
                "permissionType": CUSTOMER_MANAGED,
                "authenticationProviders": ["AWS_SSO"],
                "workspaceRoleArn": SHORTEST_ROLE,
            }),
            Some(SHORTEST_ROLE.to_string()),
        ),
        (
            "a customer-managed workspace carrying the longest role the member admits",
            json!({
                "accountAccessType": "CURRENT_ACCOUNT",
                "permissionType": CUSTOMER_MANAGED,
                "authenticationProviders": ["AWS_SSO"],
                "workspaceRoleArn": longest_role(),
            }),
            Some(longest_role()),
        ),
        (
            "a customer-managed workspace with organization account access, its units and \
             the role",
            json!({
                "accountAccessType": "ORGANIZATION",
                "permissionType": CUSTOMER_MANAGED,
                "authenticationProviders": ["SAML"],
                "workspaceOrganizationalUnits": [ORGANIZATIONAL_UNIT],
                "workspaceRoleArn": CREATED_ROLE,
                "organizationRoleName": ORGANIZATION_ROLE,
            }),
            Some(CREATED_ROLE.to_string()),
        ),
        (
            // The condition is on a customer-managed record only, so a record that is not
            // one is minted with no role at all.
            "a workspace that is not customer managed and carries no role",
            service_managed_create(),
            None,
        ),
        (
            "a workspace that is not customer managed and carries a role anyway",
            service_managed_with_role_create(),
            Some(CREATED_ROLE.to_string()),
        ),
    ]
}

/// The other side of the same rule: a create whose record the condition admits is accepted,
/// and `DescribeWorkspace` reports the role it stored — so the refusal above comes from the
/// condition and not from the pair being rejected outright.
#[tokio::test]
async fn create_workspace_admits_every_record_the_condition_allows() {
    let router = emulator();
    for (case, request, expected) in creates_the_condition_admits() {
        let permission_type = request["permissionType"]
            .as_str()
            .unwrap_or_default()
            .to_string();

        let created = create(&router, request).await;
        assert_eq!(
            created.status, 202,
            "case {case:?}: expected HTTP 202, got {} with {:?}",
            created.status, created.body
        );
        let id = workspace_of(&created)["id"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the create must answer a workspace id, got {:?}",
                    created.body
                )
            })
            .to_string();

        // Read the record back through the implemented reader: what the create stored is
        // what a later caller sees.
        let described = workspace_of(&describe(&router, &id).await);
        assert_eq!(
            at(&described, "/permissionType"),
            json!(permission_type),
            "case {case:?}: expected permissionType {permission_type}, got {:?}",
            at(&described, "/permissionType")
        );
        let reported = at(&described, "/workspaceRoleArn");
        let expected = expected.map(Value::from).unwrap_or(Value::Null);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {MEMBER} {expected:?}, got {reported:?}"
        );
    }
}

/// THE RULE across the writers: the record the condition rules out is refused the same way
/// by BOTH writers of a workspace, so no order of calls leaves a customer-managed workspace
/// holding no role for a read to report.
#[tokio::test]
async fn neither_writer_stores_a_customer_managed_workspace_without_a_role() {
    let router = emulator();

    // The create: the record it would mint is the one the condition rules out.
    let refused_create = create(
        &router,
        json!({
            "accountAccessType": "CURRENT_ACCOUNT",
            "permissionType": CUSTOMER_MANAGED,
            "authenticationProviders": ["AWS_SSO"],
        }),
    )
    .await;
    assert_refuses_the_member("the create of the ruled-out record", &refused_create);

    // The update, on a workspace the create did mint holding no role: the permission type
    // alone, and the permission type beside members the condition does not mention.
    let id = active_workspace(&router, service_managed_create()).await;
    for (case, patch) in [
        (
            "the permission type against a stored record holding no role",
            json!({"permissionType": CUSTOMER_MANAGED}),
        ),
        (
            "the permission type beside a member no condition mentions",
            json!({"permissionType": CUSTOMER_MANAGED, "workspaceName": "renamed"}),
        ),
    ] {
        let refused = update(&router, &id, patch).await;
        assert_refuses_the_member(case, &refused);
    }

    // And the record is as the accepted create left it: not customer managed, holding no
    // role for a read to report.
    let described = workspace_of(&describe(&router, &id).await);
    assert_eq!(
        at(&described, "/permissionType"),
        json!(SERVICE_MANAGED),
        "the stored record must still be {SERVICE_MANAGED}, got {:?}",
        at(&described, "/permissionType")
    );
    assert_eq!(
        at(&described, "/workspaceRoleArn"),
        Value::Null,
        "no refused call may leave the record {CUSTOMER_MANAGED}, got {:?}",
        at(&described, "/permissionType")
    );

    // The update that carries the role the condition requires is accepted, and the record
    // it leaves behind is the only customer-managed one this service will report.
    let accepted = update(
        &router,
        &id,
        json!({"permissionType": CUSTOMER_MANAGED, "workspaceRoleArn": UPDATED_ROLE}),
    )
    .await;
    assert_eq!(
        accepted.status, 202,
        "the update that satisfies the condition must be accepted, got {} with {:?}",
        accepted.status, accepted.body
    );
    let described = workspace_of(&describe(&router, &id).await);
    assert_eq!(
        at(&described, "/workspaceRoleArn"),
        json!(UPDATED_ROLE),
        "the accepted update must store the role, got {:?}",
        at(&described, "/workspaceRoleArn")
    );
}

/// THE RULE on what a refused create leaves behind, read through the member that would
/// report it: a refused request is not a create, so its `clientToken` names no workspace
/// and the same token used again mints one.
#[tokio::test]
async fn a_refused_create_leaves_its_client_token_unspent() {
    // `ClientToken` is `@pattern("^[!-~]{1,64}$")`
    // (`smithy_query(query="shape",shape="ClientToken")`).
    let token = "role-condition-token";

    let router = emulator();
    let refused = create(
        &router,
        json!({
            "accountAccessType": "CURRENT_ACCOUNT",
            "permissionType": CUSTOMER_MANAGED,
            "authenticationProviders": ["AWS_SSO"],
            "clientToken": token,
        }),
    )
    .await;
    assert_refuses_the_member("a refused create carrying a client token", &refused);

    let mut request = customer_managed_create();
    request["clientToken"] = json!(token);
    let accepted = create(&router, request).await;
    assert_eq!(
        accepted.status, 202,
        "the same token must be free to name a workspace, got {} with {:?}",
        accepted.status, accepted.body
    );
    let described = workspace_of(
        &describe(
            &router,
            workspace_of(&accepted)["id"].as_str().unwrap_or_default(),
        )
        .await,
    );
    assert_eq!(
        at(&described, "/workspaceRoleArn"),
        json!(CREATED_ROLE),
        "the accepted create must store its own role, got {:?}",
        at(&described, "/workspaceRoleArn")
    );
}
