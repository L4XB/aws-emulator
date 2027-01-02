// SPDX-License-Identifier: CC0-1.0

//! WHICH RESOURCE an authorization refusal of this service names, driven end to end over the
//! real wire path.
//!
//! THE RULE UNDER TEST: the resource an action is judged against, and so the resource its
//! `AccessDeniedException` names, is the one the request's OWN route addresses — the instance
//! when the request names one, and otherwise the COLLECTION that route publishes: the
//! workspaces collection for the operations bound beneath `/workspaces`, and the version
//! catalogue (`/versions`) for the one bound to it
//! (`smithy_query(query="digest")` carries each operation's `http` binding). It is the same
//! ARN whichever of IAM's rules refused the request, so the resource clause does not move
//! with the reason clause.
//!
//! The tables span what the rule generalises over: which route the request names (a
//! collection of each of this service's two planes, and one workspace) and which rule refused
//! it (the default deny of a request no statement allows, an explicit deny, and a permissions
//! boundary that withholds the action).

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;

use super::{
    assert_refusal, call_as, given_role_policy, given_session, given_workspace,
    router_with_identity, session_arn, workspace_arn, workspaces_arn, ROLE, SESSION_KEY_ID,
};

/// The ARN of this account's version catalogue in the Region every call is signed for,
/// spelled out here rather than imported: Amazon Managed Grafana's resource section carries a
/// leading `/`, and the catalogue is the resource `GET /versions` addresses.
fn versions_arn() -> String {
    format!(
        "arn:aws:grafana:eu-west-1:{}:/versions",
        ::engine::emulator_account_id()
    )
}

/// A managed policy of AWS's own catalog whose document the emulator holds and which grants
/// nothing of this service — so a principal it caps has no permission to any Grafana action,
/// whatever its identity-based policies allow. SOURCE: IAM's catalog of AWS-managed policies
/// (`AWSCloudFormationReadOnlyAccess`, a read-only grant over one other service).
const BOUNDARY_POLICY_ARN: &str = "arn:aws:iam::aws:policy/AWSCloudFormationReadOnlyAccess";

/// A policy allowing `actions` on every resource.
fn allow(actions: Value) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": "Allow", "Action": actions, "Resource": "*" }]
    })
}

/// Cap the role with the managed policy `policy_arn`, as `iam:PutRolePermissionsBoundary`
/// records one: the boundary travels as the ARN of a managed policy.
fn given_role_boundary(engine: &Arc<engine::InMemoryEngine>, policy_arn: &str) {
    let store = iam::service_state(&**engine).expect("the IAM store");
    let mut store = store.lock();
    let role = store
        .roles
        .get_mut(&iam::name_key(ROLE))
        .expect("the seeded role");
    role.permissions_boundary = Some(
        ::service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::AttachedPermissionsBoundary {
            permissions_boundary_type: Some(iam::PERMISSIONS_BOUNDARY_TYPE.to_string()),
            permissions_boundary_arn: Some(policy_arn.to_string()),
        },
    );
}

/// Which of IAM's rules a row refuses the request by.
#[derive(Debug, Clone, Copy)]
enum Refused {
    /// No statement allows the action.
    DefaultDeny,
    /// A `Deny` statement covers it.
    ExplicitDeny,
    /// The identity-based policies allow it and the permissions boundary does not.
    BoundaryWithholds,
}

impl Refused {
    /// The clause IAM closes the refusal with.
    fn reason(self, action: &str) -> String {
        match self {
            Self::DefaultDeny => {
                format!("because no identity-based policy allows the {action} action")
            }
            Self::ExplicitDeny => "with an explicit deny in an identity-based policy".to_string(),
            Self::BoundaryWithholds => {
                format!("because no permissions boundary allows the {action} action")
            }
        }
    }

    /// The identity-based document this row puts in force on the principal.
    fn document(self) -> Option<Value> {
        match self {
            Self::DefaultDeny => None,
            Self::ExplicitDeny => Some(json!({
                "Statement": [
                    { "Effect": "Allow", "Action": "*", "Resource": "*" },
                    { "Effect": "Deny", "Action": "grafana:*", "Resource": "*" },
                ],
            })),
            // The boundary row must be refused by the BOUNDARY and not by the identity, so
            // the identity-based policies allow the action outright.
            Self::BoundaryWithholds => Some(allow(json!("*"))),
        }
    }
}

/// THE RULE: every refusal names the resource the request's own route addresses — the version
/// catalogue for the route that publishes it, the workspaces collection for the listing of
/// them, and one workspace for a request that names one — whichever of IAM's rules refused.
#[tokio::test]
async fn a_refusal_names_the_resource_the_requests_own_route_addresses() {
    for refused in [
        Refused::DefaultDeny,
        Refused::ExplicitDeny,
        Refused::BoundaryWithholds,
    ] {
        let (router, engine) = router_with_identity();
        given_session(&engine);
        // The fixture is created with the account's own credential, which this gate does not
        // bound, so it exists whatever the row then puts in force on the role.
        let id = given_workspace(&router, &engine).await;
        given_role_policy(&engine, refused.document().as_ref());
        if matches!(refused, Refused::BoundaryWithholds) {
            given_role_boundary(&engine, BOUNDARY_POLICY_ARN);
        }

        // (case, the URI called, the action judged, the resource the refusal must name)
        let rows: Vec<(&str, String, &str, String)> = vec![
            (
                "the version catalogue, which names no workspace",
                "/versions".to_string(),
                "grafana:ListVersions",
                versions_arn(),
            ),
            (
                "the version catalogue paged, still naming no workspace",
                "/versions?maxResults=1".to_string(),
                "grafana:ListVersions",
                versions_arn(),
            ),
            (
                "the version catalogue scoped to one workspace",
                format!("/versions?workspace-id={id}"),
                "grafana:ListVersions",
                workspace_arn(&id),
            ),
            (
                "the workspaces collection",
                "/workspaces".to_string(),
                "grafana:ListWorkspaces",
                workspaces_arn(),
            ),
            (
                "one workspace",
                format!("/workspaces/{id}"),
                "grafana:DescribeWorkspace",
                workspace_arn(&id),
            ),
        ];

        for (row, uri, action, resource) in rows {
            let case = format!("{row} refused {refused:?}");
            let answer = call_as(&router, SESSION_KEY_ID, "GET", &uri, None).await;
            assert_refusal(
                &case,
                &answer,
                &format!(
                    "User: {} is not authorized to perform: {action} on resource: {resource} {}",
                    session_arn(),
                    refused.reason(action)
                ),
            );
        }
    }
}
