// SPDX-License-Identifier: CC0-1.0

//! WHICH WORKSPACE RECORDS `organizationRoleName` can reach the store on, end to end over
//! HTTP.
//!
//! Every assertion goes through the router, so each case exercises routing,
//! deserialization, the handler, the persisted state and serialization — the same path a
//! client takes.
//!
//! THE RULE UNDER TEST: `organizationRoleName` "can only be used with a workspace that has
//! the `permissionType` set to `CUSTOMER_MANAGED`"
//! (`smithy_query(query="doc",shape="UpdateWorkspaceRequest",member="organizationRoleName")`).
//! The condition is on the RECORD, not on the call that writes it, so EVERY writer of a
//! workspace judges the member against the permission type its own request leaves behind —
//! the create that mints the record as much as the update that patches one — refuses a
//! request whose record the condition rules out with 400 `ValidationException` naming the
//! member at fault, and writes nothing. A workspace that is not customer managed therefore
//! never carries the member for a read to report, whichever call was made.
//!
//! The tables span what the rule generalises over: WHICH writer is called (the create and
//! the update), the value the member carries (a plain role name and both published bounds
//! of `OrganizationRoleName`'s own `@length(min: 1, max: 2048)`), the other members the
//! request carries (the account access type and the organizational units that type needs, a
//! workspace role, a name, a description, tags, the authentication providers), and the
//! permission type the record ends up with. The last table spans SEQUENCES of calls, so the
//! condition is shown to hold of the store after any order of writes and not only of one
//! request.
//!
//! It is a CHILD module of `workspace_refusal_messages` rather than a suite of its own
//! because this crate still declares each suite by hand in `tests/all.rs`, which a fix may
//! not edit; a module declared from a declared suite needs no entry there, and keeps the
//! same place once the crate adopts the `automod` layout. It shares that suite's
//! `emulator`, `call` and `Answer`, so a refusal is read the same way here as there.

use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::{
    active_workspace, at, call, create, describe, emulator, update, workspace_of, Answer, ACTIVE,
    CLOCK_DEADLINE, CREATED_ROLE, CUSTOMER_MANAGED, FIELD_VALIDATION_FAILED, ORGANIZATION_ROLE,
    POLL_INTERVAL, SERVICE_MANAGED, UPDATED_ROLE,
};

/// The modelled refusal of a member value, and the status its `@httpError` publishes.
const VALIDATION_EXCEPTION: &str = "ValidationException";
const VALIDATION_STATUS: u16 = 400;

/// The member whose condition is under test, as the wire spells it.
const MEMBER: &str = "organizationRoleName";

/// `OrganizationRoleName` is `@length(min: 1, max: 2048)` with no pattern
/// (`smithy_query(query="shape",shape="OrganizationRoleName")`), so the shortest and the
/// longest value the member admits are both role names the condition must judge the same
/// way as any other.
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

/// The creates that would mint a workspace which is not customer managed while carrying the
/// member: the combination the condition rules out, reached through the create.
fn creates_the_condition_rules_out() -> Vec<(&'static str, Value)> {
    vec![
        (
            "the smallest create the model admits, carrying the member",
            json!({
                "accountAccessType": "CURRENT_ACCOUNT",
                "permissionType": SERVICE_MANAGED,
                "authenticationProviders": ["AWS_SSO"],
                "organizationRoleName": ORGANIZATION_ROLE,
            }),
        ),
        (
            "organization account access with the organizational units that type needs",
            json!({
                "accountAccessType": "ORGANIZATION",
                "permissionType": SERVICE_MANAGED,
                "authenticationProviders": ["SAML"],
                "workspaceOrganizationalUnits": [ORGANIZATIONAL_UNIT],
                "organizationRoleName": ORGANIZATION_ROLE,
            }),
        ),
        (
            "beside the workspace role the condition does not mention",
            json!({
                "accountAccessType": "CURRENT_ACCOUNT",
                "permissionType": SERVICE_MANAGED,
                "authenticationProviders": ["AWS_SSO", "SAML"],
                "workspaceRoleArn": CREATED_ROLE,
                "organizationRoleName": ORGANIZATION_ROLE,
            }),
        ),
        (
            "beside members no condition mentions: a name, a description and tags",
            json!({
                "accountAccessType": "CURRENT_ACCOUNT",
                "permissionType": SERVICE_MANAGED,
                "authenticationProviders": ["AWS_SSO"],
                "workspaceName": "service-managed-with-organization-role",
                "workspaceDescription": "the combination the condition rules out",
                "tags": {"team": "observability"},
                "organizationRoleName": ORGANIZATION_ROLE,
            }),
        ),
        (
            "the shortest role name the member admits",
            json!({
                "accountAccessType": "CURRENT_ACCOUNT",
                "permissionType": SERVICE_MANAGED,
                "authenticationProviders": ["AWS_SSO"],
                "organizationRoleName": SHORTEST_ROLE,
            }),
        ),
        (
            "the longest role name the member admits",
            json!({
                "accountAccessType": "CURRENT_ACCOUNT",
                "permissionType": SERVICE_MANAGED,
                "authenticationProviders": ["AWS_SSO"],
                "organizationRoleName": longest_role(),
            }),
        ),
    ]
}

/// THE RULE on the create: a request that would mint a workspace which is not customer
/// managed carrying `organizationRoleName` is refused, and mints nothing.
#[tokio::test]
async fn create_workspace_refuses_organization_role_name_off_a_customer_managed_workspace() {
    let router = emulator();
    for (case, request) in creates_the_condition_rules_out() {
        let held_before = workspace_count(&router).await;

        let refused = create(&router, request).await;
        assert_refuses_the_member(case, &refused);

        // Nothing is minted for a refused create: the store holds what it held, so no read
        // can report the combination the condition rules out.
        let held_after = workspace_count(&router).await;
        assert_eq!(
            held_after, held_before,
            "case {case:?}: a refused create must mint nothing, the account went from \
             {held_before} to {held_after} workspaces"
        );
    }
}

/// The creates the condition admits, each with the `organizationRoleName` a read of the
/// record must report afterwards (`None` for the one that carries no member).
fn creates_the_condition_admits() -> Vec<(&'static str, Value, Option<String>)> {
    vec![
        (
            "a customer-managed workspace carrying the member",
            json!({
                "accountAccessType": "CURRENT_ACCOUNT",
                "permissionType": CUSTOMER_MANAGED,
                "authenticationProviders": ["AWS_SSO"],
                "workspaceRoleArn": CREATED_ROLE,
                "organizationRoleName": ORGANIZATION_ROLE,
            }),
            Some(ORGANIZATION_ROLE.to_string()),
        ),
        (
            "a customer-managed workspace with organization account access and its units",
            json!({
                "accountAccessType": "ORGANIZATION",
                "permissionType": CUSTOMER_MANAGED,
                "authenticationProviders": ["SAML"],
                "workspaceOrganizationalUnits": [ORGANIZATIONAL_UNIT],
                "workspaceRoleArn": CREATED_ROLE,
                "organizationRoleName": ORGANIZATION_ROLE,
            }),
            Some(ORGANIZATION_ROLE.to_string()),
        ),
        (
            "a customer-managed workspace carrying the shortest role name",
            json!({
                "accountAccessType": "CURRENT_ACCOUNT",
                "permissionType": CUSTOMER_MANAGED,
                "authenticationProviders": ["AWS_SSO"],
                "workspaceRoleArn": CREATED_ROLE,
                "organizationRoleName": SHORTEST_ROLE,
            }),
            Some(SHORTEST_ROLE.to_string()),
        ),
        (
            "a customer-managed workspace carrying the longest role name",
            json!({
                "accountAccessType": "CURRENT_ACCOUNT",
                "permissionType": CUSTOMER_MANAGED,
                "authenticationProviders": ["AWS_SSO"],
                "workspaceRoleArn": CREATED_ROLE,
                "organizationRoleName": longest_role(),
            }),
            Some(longest_role()),
        ),
        (
            "a workspace that is not customer managed and carries no member",
            json!({
                "accountAccessType": "CURRENT_ACCOUNT",
                "permissionType": SERVICE_MANAGED,
                "authenticationProviders": ["AWS_SSO"],
            }),
            None,
        ),
    ]
}

/// The other side of the same rule: a create whose record the condition admits is accepted,
/// and `DescribeWorkspace` reports the member it stored — so the refusal above comes from
/// the condition and not from the member being rejected outright.
#[tokio::test]
async fn create_workspace_admits_organization_role_name_on_a_customer_managed_workspace() {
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
        let reported = at(&described, "/organizationRoleName");
        let expected = expected.map(Value::from).unwrap_or(Value::Null);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected organizationRoleName {expected:?}, got {reported:?}"
        );
    }
}

/// THE RULE across the writers: the combination the condition rules out is refused the same
/// way by BOTH writers of a workspace record, so no order of calls leaves a workspace that
/// is not customer managed carrying the member.
#[tokio::test]
async fn neither_writer_stores_organization_role_name_off_a_customer_managed_workspace() {
    let router = emulator();

    // The create: the record it would mint is the one the condition rules out.
    let refused_create = create(
        &router,
        json!({
            "accountAccessType": "CURRENT_ACCOUNT",
            "permissionType": SERVICE_MANAGED,
            "authenticationProviders": ["AWS_SSO"],
            "organizationRoleName": ORGANIZATION_ROLE,
        }),
    )
    .await;
    assert_refuses_the_member("the create of the ruled-out record", &refused_create);

    // The update, on a workspace the create did mint without the member: the member against
    // the stored permission type, and the member alongside that permission type in one
    // request.
    let id = active_workspace(
        &router,
        json!({
            "accountAccessType": "CURRENT_ACCOUNT",
            "permissionType": SERVICE_MANAGED,
            "authenticationProviders": ["AWS_SSO"],
        }),
    )
    .await;
    for (case, patch) in [
        (
            "the member against the stored service-managed record",
            json!({"organizationRoleName": ORGANIZATION_ROLE}),
        ),
        (
            "the member alongside the permission type that rules it out",
            json!({"permissionType": SERVICE_MANAGED, "organizationRoleName": ORGANIZATION_ROLE}),
        ),
    ] {
        let refused = update(&router, &id, patch).await;
        assert_refuses_the_member(case, &refused);
    }

    // And the record is as the accepted create left it: not customer managed, carrying no
    // member for a read to report.
    let described = workspace_of(&describe(&router, &id).await);
    assert_eq!(
        at(&described, "/permissionType"),
        json!(SERVICE_MANAGED),
        "the stored record must still be {SERVICE_MANAGED}, got {:?}",
        at(&described, "/permissionType")
    );
    assert_eq!(
        at(&described, "/organizationRoleName"),
        Value::Null,
        "no refused call may leave {MEMBER} on a workspace that is not {CUSTOMER_MANAGED}, \
         got {:?}",
        at(&described, "/organizationRoleName")
    );
}

// --- the condition across a SEQUENCE of calls -------------------------------------------

/// The other member of the pair this condition runs between, as the wire spells it.
///
/// A request that would leave the ruled-out record behind is refused for one of the two: the
/// member itself when the request carries it, and the permission type when the request asks
/// for the one move that member may not be used for — "Do not use this to convert a
/// `CUSTOMER_MANAGED` workspace to `SERVICE_MANAGED`"
/// (`smithy_query(query="doc",shape="UpdateWorkspaceRequest",member="permissionType")`),
/// which is the only way a stored `organizationRoleName` could be left on a record that
/// stops being customer managed.
const PERMISSION_TYPE_MEMBER: &str = "permissionType";

/// The status an accepted write to a workspace answers (`UpdateWorkspace` is `202`).
const ACCEPTED_STATUS: u16 = 202;

/// Look again until the workspace reports `ACTIVE`, so the NEXT call of a sequence is not
/// answered as the conflict an in-flight change is. The loop waits for the CONDITION a read
/// reports, never for a span of time.
async fn settle(router: &MultiServiceRouter, id: &str, case: &str) {
    let deadline = Instant::now() + CLOCK_DEADLINE;
    loop {
        let described = describe(router, id).await;
        if described.body["workspace"]["status"].as_str() == Some(ACTIVE) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the workspace never reached {ACTIVE}, last read {} with {:?}",
            described.status,
            described.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// THE CONDITION, asserted on the STORED record a read reports at any point of a sequence: a
/// workspace that carries the member is customer managed, whichever calls were made.
fn assert_stored_record_satisfies_the_condition(case: &str, stage: &str, workspace: &Value) {
    let carried = at(workspace, "/organizationRoleName");
    let permission_type = at(workspace, "/permissionType");
    assert!(
        carried.is_null() || permission_type == json!(CUSTOMER_MANAGED),
        "case {case:?} after {stage}: a workspace reporting {MEMBER} must be \
         {CUSTOMER_MANAGED}, got permissionType {permission_type:?} with {MEMBER} {carried:?}"
    );
}

/// THE RULE, asserted on one refusal of a request that would leave the ruled-out record:
/// 400 `ValidationException`, classified as a member failure, naming one member of the pair
/// at fault in `fieldList` and stating the permission type the condition names.
fn assert_refuses_the_ruled_out_record(case: &str, stage: &str, answer: &Answer) {
    assert_eq!(
        answer.status, VALIDATION_STATUS,
        "case {case:?} {stage}: expected HTTP {VALIDATION_STATUS}, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.error_code(),
        VALIDATION_EXCEPTION,
        "case {case:?} {stage}: expected {VALIDATION_EXCEPTION}, got {:?}",
        answer.body
    );
    assert_eq!(
        answer.body["reason"].as_str().unwrap_or_default(),
        FIELD_VALIDATION_FAILED,
        "case {case:?} {stage}: expected reason {FIELD_VALIDATION_FAILED}, got {:?}",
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
        named
            .iter()
            .any(|name| name == MEMBER || name == PERMISSION_TYPE_MEMBER),
        "case {case:?} {stage}: the refusal must name {MEMBER} or {PERMISSION_TYPE_MEMBER} in \
         its fieldList, got {named:?}"
    );
    assert!(
        answer.message().contains(CUSTOMER_MANAGED),
        "case {case:?} {stage}: the message must state the permission type the condition \
         names, {CUSTOMER_MANAGED}, got {:?}",
        answer.message()
    );
}

/// One sequence of calls to the writers of a workspace record: the create it starts from,
/// the updates sent in order with the status the rule gives each, and what
/// `DescribeWorkspace` must report once the whole sequence has run.
struct Sequence {
    case: &'static str,
    created_with: Value,
    updates: Vec<(Value, u16)>,
    reported_permission_type: &'static str,
    reported_role_name: Option<String>,
}

/// The sequences the rule has to hold over. They span what it generalises over: WHICH call
/// would leave the ruled-out record (the update that flips the permission type alone, the
/// update that adds the member alone, and both members in one request), WHERE the deciding
/// stored values came from (the create, one earlier update, two of them), the value the
/// member carries (a plain role name and both published bounds of
/// `OrganizationRoleName`'s own `@length(min: 1, max: 2048)`), how many calls the sequence
/// makes, and the other members the record and the requests carry (the account access type
/// with the organizational units that type needs, a workspace role, a new role, a name, a
/// description).
fn sequences_of_calls() -> Vec<Sequence> {
    vec![
        Sequence {
            case: "the create stores the member, then an update asks for the permission type \
                   that rules it out",
            created_with: json!({
                "accountAccessType": "CURRENT_ACCOUNT",
                "permissionType": CUSTOMER_MANAGED,
                "authenticationProviders": ["AWS_SSO"],
                "workspaceRoleArn": CREATED_ROLE,
                "organizationRoleName": ORGANIZATION_ROLE,
            }),
            updates: vec![(json!({"permissionType": SERVICE_MANAGED}), VALIDATION_STATUS)],
            reported_permission_type: CUSTOMER_MANAGED,
            reported_role_name: Some(ORGANIZATION_ROLE.to_string()),
        },
        Sequence {
            case: "the longest role name the member admits, against the same move beside a \
                   member no condition mentions",
            created_with: json!({
                "accountAccessType": "CURRENT_ACCOUNT",
                "permissionType": CUSTOMER_MANAGED,
                "authenticationProviders": ["SAML"],
                "workspaceRoleArn": CREATED_ROLE,
                "organizationRoleName": longest_role(),
            }),
            updates: vec![(
                json!({
                    "permissionType": SERVICE_MANAGED,
                    "workspaceDescription": "no longer customer managed",
                }),
                VALIDATION_STATUS,
            )],
            reported_permission_type: CUSTOMER_MANAGED,
            reported_role_name: Some(longest_role()),
        },
        Sequence {
            case: "an earlier update stores the shortest role name, then the move is asked for",
            created_with: json!({
                "accountAccessType": "CURRENT_ACCOUNT",
                "permissionType": SERVICE_MANAGED,
                "authenticationProviders": ["AWS_SSO"],
            }),
            updates: vec![
                (
                    json!({
                        "permissionType": CUSTOMER_MANAGED,
                        "workspaceRoleArn": CREATED_ROLE,
                        "organizationRoleName": SHORTEST_ROLE,
                    }),
                    ACCEPTED_STATUS,
                ),
                (json!({"permissionType": SERVICE_MANAGED}), VALIDATION_STATUS),
            ],
            reported_permission_type: CUSTOMER_MANAGED,
            reported_role_name: Some(SHORTEST_ROLE.to_string()),
        },
        Sequence {
            case: "the member alone, added to a stored record that is not customer managed",
            created_with: json!({
                "accountAccessType": "CURRENT_ACCOUNT",
                "permissionType": SERVICE_MANAGED,
                "authenticationProviders": ["AWS_SSO"],
            }),
            updates: vec![(
                json!({"organizationRoleName": ORGANIZATION_ROLE}),
                VALIDATION_STATUS,
            )],
            reported_permission_type: SERVICE_MANAGED,
            reported_role_name: None,
        },
        Sequence {
            case: "the member and the permission type that rules it out in one request, on a \
                   customer-managed record carrying no member",
            created_with: json!({
                "accountAccessType": "CURRENT_ACCOUNT",
                "permissionType": CUSTOMER_MANAGED,
                "authenticationProviders": ["AWS_SSO"],
                "workspaceRoleArn": CREATED_ROLE,
            }),
            updates: vec![(
                json!({
                    "permissionType": SERVICE_MANAGED,
                    "organizationRoleName": ORGANIZATION_ROLE,
                }),
                VALIDATION_STATUS,
            )],
            reported_permission_type: CUSTOMER_MANAGED,
            reported_role_name: None,
        },
        Sequence {
            case: "organization account access and its units, with the member replaced before \
                   the move is asked for",
            created_with: json!({
                "accountAccessType": "ORGANIZATION",
                "permissionType": CUSTOMER_MANAGED,
                "authenticationProviders": ["SAML"],
                "workspaceOrganizationalUnits": [ORGANIZATIONAL_UNIT],
                "workspaceRoleArn": CREATED_ROLE,
                "organizationRoleName": ORGANIZATION_ROLE,
            }),
            updates: vec![
                (
                    json!({"organizationRoleName": SHORTEST_ROLE}),
                    ACCEPTED_STATUS,
                ),
                (json!({"permissionType": SERVICE_MANAGED}), VALIDATION_STATUS),
            ],
            reported_permission_type: CUSTOMER_MANAGED,
            reported_role_name: Some(SHORTEST_ROLE.to_string()),
        },
        Sequence {
            case: "a workspace an update made customer managed, then given the member by a \
                   second update, then asked to go back",
            created_with: json!({
                "accountAccessType": "CURRENT_ACCOUNT",
                "permissionType": SERVICE_MANAGED,
                "authenticationProviders": ["AWS_SSO"],
                "workspaceRoleArn": CREATED_ROLE,
            }),
            updates: vec![
                (json!({"permissionType": CUSTOMER_MANAGED}), ACCEPTED_STATUS),
                (
                    json!({
                        "organizationRoleName": ORGANIZATION_ROLE,
                        "workspaceRoleArn": UPDATED_ROLE,
                        "workspaceName": "customer-managed-by-the-api",
                    }),
                    ACCEPTED_STATUS,
                ),
                (json!({"permissionType": SERVICE_MANAGED}), VALIDATION_STATUS),
            ],
            reported_permission_type: CUSTOMER_MANAGED,
            reported_role_name: Some(ORGANIZATION_ROLE.to_string()),
        },
        Sequence {
            case: "a record no call ever asks the member for, which the condition leaves alone",
            created_with: json!({
                "accountAccessType": "CURRENT_ACCOUNT",
                "permissionType": SERVICE_MANAGED,
                "authenticationProviders": ["AWS_SSO"],
            }),
            updates: vec![
                (
                    json!({"workspaceDescription": "the member is never carried"}),
                    ACCEPTED_STATUS,
                ),
                (json!({"permissionType": SERVICE_MANAGED}), ACCEPTED_STATUS),
            ],
            reported_permission_type: SERVICE_MANAGED,
            reported_role_name: None,
        },
    ]
}

/// THE RULE over a SEQUENCE of calls: the condition is on the RECORD, so no order of writes
/// leaves a workspace that is not customer managed carrying the member — the call that would
/// leave that record behind is refused 400 `ValidationException` whichever member of the
/// pair it carries, writes nothing, and every read in between reports a record the condition
/// admits.
#[tokio::test]
async fn no_sequence_of_calls_leaves_organization_role_name_off_a_customer_managed_workspace() {
    let router = emulator();
    for sequence in sequences_of_calls() {
        let Sequence {
            case,
            created_with,
            updates,
            reported_permission_type,
            reported_role_name,
        } = sequence;

        let id = active_workspace(&router, created_with).await;
        assert_stored_record_satisfies_the_condition(
            case,
            "the create",
            &workspace_of(&describe(&router, &id).await),
        );

        for (index, (patch, status)) in updates.into_iter().enumerate() {
            let stage = format!("at update {}", index + 1);
            let before = workspace_of(&describe(&router, &id).await);

            let answered = update(&router, &id, patch).await;
            if status == VALIDATION_STATUS {
                assert_refuses_the_ruled_out_record(case, &stage, &answered);
                // Nothing is written for a refused update: the record is as the last
                // accepted call left it, so no read can report the ruled-out combination.
                let after = workspace_of(&describe(&router, &id).await);
                assert_eq!(
                    before, after,
                    "case {case:?} {stage}: a refused update must leave the stored record \
                     untouched"
                );
            } else {
                assert_eq!(
                    answered.status, status,
                    "case {case:?} {stage}: expected HTTP {status}, got {} with {:?}",
                    answered.status, answered.body
                );
                settle(&router, &id, case).await;
            }

            assert_stored_record_satisfies_the_condition(
                case,
                &stage,
                &workspace_of(&describe(&router, &id).await),
            );
        }

        let described = workspace_of(&describe(&router, &id).await);
        assert_eq!(
            at(&described, "/permissionType"),
            json!(reported_permission_type),
            "case {case:?}: expected permissionType {reported_permission_type}, got {:?}",
            at(&described, "/permissionType")
        );
        let reported = at(&described, "/organizationRoleName");
        let expected = reported_role_name.map(Value::from).unwrap_or(Value::Null);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {MEMBER} {expected:?}, got {reported:?}"
        );
    }
}
