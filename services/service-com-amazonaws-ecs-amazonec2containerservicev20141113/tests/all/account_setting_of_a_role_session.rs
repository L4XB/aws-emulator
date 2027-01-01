// SPDX-License-Identifier: CC0-1.0

//! WHICH principal an account setting made by a ROLE SESSION belongs to, driven end to end over
//! the real wire path: the role is created through IAM's own API, assumed through STS's own API,
//! and the setting is written and read back with the credential that assume minted.
//!
//! # The rule under test
//!
//! > `Setting$principalArn` is "the ARN of the principal. It can be a user, role, or the root
//! > user. If this field is omitted, the authenticated user is assumed" — a user, a role or the
//! > root user, which are IAM identities. A credential obtained by assuming a role speaks for
//! > that ROLE: `sts:GetCallerIdentity` reports it as the session the assume minted
//! > (`arn:aws:sts::<account>:assumed-role/<role>/<session>`), and the setting such a request
//! > writes belongs to the role itself (`arn:aws:iam::<account>:role/<role>`), which is what
//! > makes an opt-in taken for the role an agent assumes apply to every host whose agent
//! > assumes it.
//!
//! So the same request may name that role's ARN explicitly — "in order to use this parameter,
//! you must be the root user, or the principal" — and every account-setting operation agrees
//! about whose setting it is: the write, the read and the read narrowed to that principal. The
//! one principal such a request may NOT name is the account's root user, whose setting is the
//! account-wide default.
//!
//! # What the rows span
//!
//! The settings written vary along what the rule generalises over: the setting's NAME (the
//! opt-in that governs a fleet's interface trunking, and one of the long-ARN opt-ins) and its
//! VALUE (`enabled` and `disabled`), each written with the principal left out and read back
//! under the role.

use serde_json::{json, Value};

use crate::ecs_wire::ACCOUNT;
use crate::mutating_request_authorization::{assumed_role, ecs_as, emulator};

/// The role whose session every call below is made with — the position a container instance's
/// agent calls from.
const HOST_ROLE: &str = "ecsInstanceRole";

/// The identity-based policy that role carries, so a write is judged on the principal it names
/// rather than refused for the permission.
fn allow_every_ecs_action() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": "Allow", "Action": "ecs:*", "Resource": "*" }],
    })
    .to_string()
}

/// A call that must answer 200, as the body it answered.
async fn succeeded(
    router: &smithy_server_runtime::MultiServiceRouter,
    key: &str,
    operation: &str,
    body: Value,
    case: &str,
) -> Value {
    let (status, answered) = ecs_as(router, key, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected {operation} to answer 200, got {status} with {answered}"
    );
    answered
}

/// The settings the response `body` reports under `member`, as `(name, value, principalArn,
/// type)` tuples.
fn reported(body: &Value, member: &str) -> Vec<(String, String, String, String)> {
    body[member]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|setting| {
            (
                setting["name"].as_str().unwrap_or_default().to_string(),
                setting["value"].as_str().unwrap_or_default().to_string(),
                setting["principalArn"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                setting["type"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

#[tokio::test]
async fn a_setting_written_by_a_role_session_belongs_to_the_role() {
    let router = emulator();
    let case = "a setting written as an assumed role";
    let session = assumed_role(&router, HOST_ROLE, Some(&allow_every_ecs_action()), case).await;
    let role_arn = format!("arn:aws:iam::{ACCOUNT}:role/{HOST_ROLE}");

    // The session the assume minted is reported as a session of the role, which is NOT the
    // principal a setting can belong to — that is what makes the rule a rule.
    assert!(
        session.session_arn.contains("assumed-role") && session.session_arn.contains(HOST_ROLE),
        "case {case:?}: expected a session of {HOST_ROLE}, got {:?}",
        session.session_arn
    );

    // (case, the setting's name, the value written)
    let rows: [(&str, &str, &str); 4] = [
        ("the trunking opt-in, on", "awsvpcTrunking", "enabled"),
        ("the trunking opt-in, off", "awsvpcTrunking", "disabled"),
        ("the Container Insights setting, on", "containerInsights", "enabled"),
        ("the Container Insights setting, off", "containerInsights", "disabled"),
    ];
    for (row, name, value) in rows {
        let case = format!("{case}: {row}");
        // The write names NO principal, so it is the caller's own — the role the credential
        // speaks for.
        let written = succeeded(
            &router,
            &session.access_key_id,
            "PutAccountSetting",
            json!({ "name": name, "value": value }),
            &case,
        )
        .await;
        let answered = reported(&json!({ "settings": [written["setting"].clone()] }), "settings");
        assert_eq!(
            answered,
            vec![(
                name.to_string(),
                value.to_string(),
                role_arn.clone(),
                "user".to_string(),
            )],
            "case {case:?}: expected the setting to belong to {role_arn}, got {written}"
        );

        // The STORE is what a later reader sees, so the write reached the role's settings and
        // not the session's: the read narrowed to that principal reports it.
        let read = succeeded(
            &router,
            &session.access_key_id,
            "ListAccountSettings",
            json!({ "name": name, "principalArn": role_arn.clone() }),
            &case,
        )
        .await;
        assert_eq!(
            reported(&read, "settings"),
            vec![(
                name.to_string(),
                value.to_string(),
                role_arn.clone(),
                "user".to_string(),
            )],
            "case {case:?}: expected the role's own setting to be reported, got {read}"
        );

        // And the same request may NAME that role: it is the principal the credential speaks
        // for, which the member allows a caller to name.
        let named = succeeded(
            &router,
            &session.access_key_id,
            "PutAccountSetting",
            json!({ "name": name, "value": value, "principalArn": role_arn.clone() }),
            &case,
        )
        .await;
        assert_eq!(
            named["setting"]["principalArn"].as_str(),
            Some(role_arn.as_str()),
            "case {case:?}: expected the named principal to be echoed, got {named}"
        );
    }

    // The account's ROOT user is the one principal no caller but itself may write: its setting
    // is the account-wide default, so naming it is refused whichever identity the request is
    // signed for — while another ROLE of the account, which is the account's own record of that
    // role, is served.
    let other_role = format!("arn:aws:iam::{ACCOUNT}:role/otherRole");
    let named = succeeded(
        &router,
        &session.access_key_id,
        "PutAccountSetting",
        json!({ "name": "awsvpcTrunking", "value": "enabled", "principalArn": other_role }),
        case,
    )
    .await;
    assert_eq!(
        named["setting"]["principalArn"].as_str(),
        Some(other_role.as_str()),
        "case {case:?}: expected another role's setting to be stored for it, got {named}"
    );
    let (status, answered) = ecs_as(
        &router,
        &session.access_key_id,
        "PutAccountSetting",
        json!({
            "name": "awsvpcTrunking",
            "value": "enabled",
            "principalArn": format!("arn:aws:iam::{ACCOUNT}:root"),
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected the account's root user to be refused, got {status} with \
         {answered}"
    );
}
