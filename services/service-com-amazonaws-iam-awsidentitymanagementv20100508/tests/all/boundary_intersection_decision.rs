// SPDX-License-Identifier: CC0-1.0

//! WHICH deny a simulation reports for a request a permissions boundary withheld, end to end
//! over the awsQuery wire — the full cross of what the identity-based policies state about a
//! request with what the ceiling states about it.
//!
//! RULE: the permissions in effect are the INTERSECTION of the identity-based grant with the
//! ceiling, and the decision reported for a request outside that intersection is the one the
//! deciding document states: a request a statement of EITHER side denies is `explicitDeny`,
//! and a request that is merely never allowed on one of the two sides — the grant is missing,
//! or the ceiling never admits it — is `implicitDeny`, what a missing Allow reads as. Only
//! `PermissionsBoundaryDecisionDetail$AllowedByPermissionsBoundary` reports which of the two
//! sides withheld it: "a value of false means that either the requested action is not allowed
//! (implicitly denied) or that the action is explicitly denied by the permissions boundary"
//! (`smithy_query(query="shape",shape="PermissionsBoundaryDecisionDetail")`), so the detail
//! does not distinguish the two, while the decision beside it does.
//!
//! The rows are the whole cross of the three things a side can state about a request (allow,
//! deny, say nothing) and differ further along what the rule generalises over: the service the
//! action belongs to, whether the statement that decides is a literal action or a wildcard run,
//! and whether the request names a resource the deciding statement is scoped to.
//!
//! Each row is decided through BOTH simulation operations, and through both ways a ceiling
//! reaches one — the managed policy ATTACHED to the entity as its boundary and a document
//! supplied in the request — because the intersection is the same intersection whichever named
//! it.
//!
//! The awsQuery harness is the one `tests/all/user_lifecycle.rs` owns and the other suites in
//! this crate share, as are the two simulation request builders
//! (`tests/all/policy_simulation.rs`, `tests/all/custom_policy_simulation.rs`), the user
//! fixture and the boundary attachment (`tests/all/permissions_boundary_ceiling.rs`).

use crate::custom_policy_simulation::simulate as simulate_custom;
use crate::permissions_boundary_ceiling::attach_boundary;
use crate::policy_simulation::{principal, reported, simulate, ALLOWED, EXPLICIT_DENY, IMPLICIT_DENY};
use crate::user_lifecycle::{elements, router};

/// The action the cross is decided about, and one of another service for the rows that vary it.
const LIST_ROLES: &str = "iam:ListRoles";
const CREATE_TOPIC: &str = "sns:CreateTopic";
const GET_OBJECT: &str = "s3:GetObject";

/// A document stating `effect` about `action` on `resource`, which is how both sides of the
/// cross are written: the identity-based policies and the ceiling are the same kind of
/// document, read for different purposes.
fn states(effect: &str, action: &str, resource: &str) -> String {
    format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"{effect}","Action":"{action}","Resource":"{resource}"}}]}}"#
    )
}

/// A document that states nothing about the action the row asks about: it is about another
/// action entirely, so the side it stands for neither grants nor denies the request.
fn states_nothing() -> String {
    states("Allow", "iam:GetAccountSummary", "*")
}

/// One row of the cross.
struct Case {
    case: &'static str,
    /// What the identity-based policies state about the request.
    identity: fn() -> String,
    /// What the ceiling states about it.
    boundary: fn() -> String,
    action: &'static str,
    /// The resource the request names, where the row is about a scoped statement.
    resource: Option<&'static str>,
    /// The decision every path must report.
    expected: &'static str,
    /// What `AllowedByPermissionsBoundary` must report beside it, as the wire spells a boolean.
    allowed_by_boundary: &'static str,
}

/// The two objects the resource-scoped rows ask about: one inside the ceiling's scope and one
/// outside it, where the identity-based grant covers both.
const INSIDE_OBJECT: &str = "arn:aws:s3:::reports/q1.csv";
const OUTSIDE_OBJECT: &str = "arn:aws:s3:::audit/q1.csv";

const CASES: &[Case] = &[
    Case {
        case: "granted and admitted",
        identity: || states("Allow", LIST_ROLES, "*"),
        boundary: || states("Allow", LIST_ROLES, "*"),
        action: LIST_ROLES,
        resource: None,
        expected: ALLOWED,
        allowed_by_boundary: "true",
    },
    Case {
        case: "granted, the ceiling never admitting it",
        identity: || states("Allow", LIST_ROLES, "*"),
        boundary: states_nothing,
        action: LIST_ROLES,
        resource: None,
        expected: IMPLICIT_DENY,
        allowed_by_boundary: "false",
    },
    Case {
        case: "granted, the ceiling denying it",
        identity: || states("Allow", LIST_ROLES, "*"),
        boundary: || states("Deny", LIST_ROLES, "*"),
        action: LIST_ROLES,
        resource: None,
        expected: EXPLICIT_DENY,
        allowed_by_boundary: "false",
    },
    Case {
        case: "nothing granted it, the ceiling admitting it as a wildcard run",
        identity: states_nothing,
        boundary: || states("Allow", "sns:*", "*"),
        action: CREATE_TOPIC,
        resource: None,
        expected: IMPLICIT_DENY,
        allowed_by_boundary: "true",
    },
    Case {
        case: "nothing granted it and the ceiling never admits it",
        identity: states_nothing,
        boundary: states_nothing,
        action: CREATE_TOPIC,
        resource: None,
        expected: IMPLICIT_DENY,
        allowed_by_boundary: "false",
    },
    Case {
        case: "nothing granted it and the ceiling denies it",
        identity: states_nothing,
        boundary: || states("Deny", "sns:*", "*"),
        action: CREATE_TOPIC,
        resource: None,
        expected: EXPLICIT_DENY,
        allowed_by_boundary: "false",
    },
    Case {
        case: "denied by the identity policies, the ceiling admitting it",
        identity: || states("Deny", LIST_ROLES, "*"),
        boundary: || states("Allow", "iam:*", "*"),
        action: LIST_ROLES,
        resource: None,
        expected: EXPLICIT_DENY,
        allowed_by_boundary: "true",
    },
    Case {
        case: "denied by the identity policies, the ceiling never admitting it",
        identity: || states("Deny", LIST_ROLES, "*"),
        boundary: states_nothing,
        action: LIST_ROLES,
        resource: None,
        expected: EXPLICIT_DENY,
        allowed_by_boundary: "false",
    },
    Case {
        case: "denied on both sides",
        identity: || states("Deny", LIST_ROLES, "*"),
        boundary: || states("Deny", LIST_ROLES, "*"),
        action: LIST_ROLES,
        resource: None,
        expected: EXPLICIT_DENY,
        allowed_by_boundary: "false",
    },
    Case {
        case: "a resource the ceiling's scoped allow covers",
        identity: || states("Allow", GET_OBJECT, "arn:aws:s3:::*"),
        boundary: || states("Allow", GET_OBJECT, "arn:aws:s3:::reports/*"),
        action: GET_OBJECT,
        resource: Some(INSIDE_OBJECT),
        expected: ALLOWED,
        allowed_by_boundary: "true",
    },
    Case {
        case: "a resource outside the ceiling's scoped allow",
        identity: || states("Allow", GET_OBJECT, "arn:aws:s3:::*"),
        boundary: || states("Allow", GET_OBJECT, "arn:aws:s3:::reports/*"),
        action: GET_OBJECT,
        resource: Some(OUTSIDE_OBJECT),
        expected: IMPLICIT_DENY,
        allowed_by_boundary: "false",
    },
    Case {
        case: "a resource the ceiling's scoped deny names",
        identity: || states("Allow", GET_OBJECT, "arn:aws:s3:::*"),
        boundary: || states("Deny", GET_OBJECT, "arn:aws:s3:::reports/*"),
        action: GET_OBJECT,
        resource: Some(INSIDE_OBJECT),
        expected: EXPLICIT_DENY,
        allowed_by_boundary: "false",
    },
];

/// Assert one answer carries the row's decision and the ceiling's own verdict beside it.
fn assert_decision(row: &Case, source: &str, status: u16, body: &str) {
    let case = row.case;
    assert_eq!(
        status, 200,
        "case {case:?} through {source}: the simulation must be served, got {status}: {body}"
    );
    let decisions = reported(body);
    let expected = vec![(row.action.to_string(), row.expected.to_string())];
    assert_eq!(
        decisions, expected,
        "case {case:?} through {source}: expected {expected:?}, got {decisions:?} in {body}"
    );
    let verdicts = elements(body, "AllowedByPermissionsBoundary");
    assert!(
        !verdicts.is_empty(),
        "case {case:?} through {source}: a simulated ceiling reports its own verdict, got \
         none: {body}"
    );
    assert!(
        verdicts.iter().all(|verdict| verdict == row.allowed_by_boundary),
        "case {case:?} through {source}: expected AllowedByPermissionsBoundary {:?}, got {:?}",
        row.allowed_by_boundary,
        verdicts
    );
}

/// The resources one row's request names, as the simulation helpers take them.
fn resources(row: &Case) -> Vec<&'static str> {
    row.resource.into_iter().collect()
}

/// RULE: `SimulateCustomPolicy` decides the cross from the documents the request supplies —
/// the identity-based policies in `PolicyInputList` and the ceiling in
/// `PermissionsBoundaryPolicyInputList`.
#[tokio::test]
async fn a_supplied_ceiling_intersects_the_supplied_grant() {
    let router = router();

    for row in CASES {
        let identity = (row.identity)();
        let boundary = vec![(
            "PermissionsBoundaryPolicyInputList.member.1".to_string(),
            (row.boundary)(),
        )];
        let (status, body) = simulate_custom(
            &router,
            &[&identity],
            &[row.action],
            &resources(row),
            &boundary,
        )
        .await;
        assert_decision(row, "a custom-policy simulation", status, &body);
    }
}

/// RULE: the same cross for `SimulatePrincipalPolicy`, whether the ceiling is the one ATTACHED
/// to the entity — "the permissions boundary sets the maximum permissions that the entity can
/// have" — or one supplied in the request, which "is used for the simulation" instead
/// (`SimulatePrincipalPolicy$PermissionsBoundaryPolicyInputList`).
#[tokio::test]
async fn an_attached_or_supplied_ceiling_intersects_a_principals_grant() {
    let router = router();

    for (index, row) in CASES.iter().enumerate() {
        let identity = (row.identity)();
        let document = (row.boundary)();

        let attached_user = format!("intersection-attached-{index}");
        let arn = principal(
            &router,
            row.case,
            &attached_user,
            &[("identity-policies", identity.as_str())],
        )
        .await;
        attach_boundary(
            &router,
            row.case,
            &attached_user,
            &format!("intersection-ceiling-{index}"),
            &document,
        )
        .await;
        let (status, body) = simulate(&router, &arn, &[row.action], &resources(row), &[]).await;
        assert_decision(row, "the attached ceiling", status, &body);

        let supplied_user = format!("intersection-supplied-{index}");
        let arn = principal(
            &router,
            row.case,
            &supplied_user,
            &[("identity-policies", identity.as_str())],
        )
        .await;
        let supplied = vec![(
            "PermissionsBoundaryPolicyInputList.member.1".to_string(),
            document,
        )];
        let (status, body) =
            simulate(&router, &arn, &[row.action], &resources(row), &supplied).await;
        assert_decision(row, "a supplied ceiling", status, &body);
    }
}
