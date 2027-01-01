// SPDX-License-Identifier: CC0-1.0

//! WHOSE account settings a request may reach, decided by the PRINCIPAL the request names and
//! the one the credential it was signed with speaks for — driven end to end over the real wire
//! path, with the credential of an IAM user created through IAM's own API beside the account's
//! own published one.
//!
//! THE RULE UNDER TEST: "In order to use this parameter, you must be the root user, or the
//! principal" (`ListAccountSettings$principalArn`, and the same sentence on the write and the
//! disable). The one principal that sentence withholds is the account's ROOT user, whose setting
//! is the account-wide default every principal without one of its own falls back to: a caller
//! that is not the root user naming it is refused `InvalidParameterException` with the one
//! sentence Amazon ECS states for it. Every OTHER principal of the account — the caller's own,
//! another IAM user, a role — is served, because a setting held for a principal is the ACCOUNT's
//! record of that principal: an agent reads the role it registers as to learn that role's
//! effective opt-in.
//!
//! The user and its access key are made the way a client makes them (`iam:CreateUser`,
//! `iam:CreateAccessKey` over the wire against the same shared engine), so the principal the
//! rule is decided on is the one IAM holds for the key the call presents — exactly the identity
//! `sts:GetCallerIdentity` reports for it.
//!
//! The rows span what the rule generalises over: the operation (the read, the write and the
//! disable), the principal named (the caller's own, the account's root user, another user, a
//! role) and the credential the call is signed with (an IAM user's own key, the key this
//! emulator publishes).

use serde_json::{json, Value};

use crate::ecs_wire::{iam, xml_element, ACCOUNT};
use crate::mutating_request_authorization::{ecs_as, emulator};

/// The access key id of the credential this emulator publishes — the key every other suite of
/// this crate signs with, which neither STS nor IAM holds a record for: it speaks for the one
/// IAM user `sts:GetCallerIdentity` reports for it.
const ACCOUNT_KEY: &str = "AKIDECSTEST";

/// The principal that key speaks for: the IAM user this emulator authenticates it as.
const EMULATOR_PRINCIPAL: &str = "emulator";

/// The one sentence an account-setting call that names the account's root user from a caller
/// that is not it is refused with.
const ROOT_ONLY_MESSAGE: &str =
    "Only the root user can view or modify the account settings for another user. You do \
     not need to specify a principalArn value to change your own account settings.";

/// The error code that refusal carries, which is also the error's shape name.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// Create the IAM user `user_name` and an access key for it, and answer the key id — each step
/// through that service's OWN API, so the key the calls below present is one IAM holds a record
/// of and resolves to that user.
///
/// The answer to `CreateAccessKey` CARRIES CREDENTIAL MATERIAL, so nothing here quotes it: only
/// the key ID, which is the part a request's credential scope names, is read out of it.
async fn user_access_key(
    router: &smithy_server_runtime::MultiServiceRouter,
    user_name: &str,
    case: &str,
) -> String {
    iam(
        router,
        "CreateUser",
        &[("UserName", user_name.to_string())],
        case,
    )
    .await;
    // The identity-based policy this service's own authorization gate judges a mutating call
    // by: without one, the write below is refused for the permission rather than for the
    // principal it names, which is not the rule under test.
    iam(
        router,
        "PutUserPolicy",
        &[
            ("UserName", user_name.to_string()),
            ("PolicyName", "ecs-account-settings".to_string()),
            (
                "PolicyDocument",
                json!({
                    "Version": "2012-10-17",
                    "Statement": [{ "Effect": "Allow", "Action": "ecs:*", "Resource": "*" }],
                })
                .to_string(),
            ),
        ],
        case,
    )
    .await;
    let minted = iam(
        router,
        "CreateAccessKey",
        &[("UserName", user_name.to_string())],
        case,
    )
    .await;
    xml_element(&minted, "AccessKeyId").unwrap_or_else(|| {
        panic!("case {case:?}: CreateAccessKey must answer an AccessKeyId for {user_name}")
    })
}

/// The ARN of an IAM user of this account.
fn user_arn(name: &str) -> String {
    format!("arn:aws:iam::{ACCOUNT}:user/{name}")
}

/// The error code and message a refused call answered with.
fn refusal_of(answered: &Value, case: &str) -> (String, String) {
    let code = answered["__type"]
        .as_str()
        .or_else(|| answered["code"].as_str())
        .unwrap_or_else(|| panic!("case {case:?}: a refusal must carry its code, got {answered}"))
        .rsplit(['#', ':'])
        .next()
        .unwrap_or_default()
        .to_string();
    let message = answered["message"]
        .as_str()
        .or_else(|| answered["Message"].as_str())
        .unwrap_or_default()
        .to_string();
    (code, message)
}

#[tokio::test]
async fn a_caller_reaches_every_principals_settings_but_the_root_users() {
    let router = emulator();
    let case = "a principal's own credential";
    let caller_name = "settings-owner";
    let caller_key = user_access_key(&router, caller_name, case).await;
    let own = user_arn(caller_name);

    // Its OWN principal, named explicitly: the write is served and stored for that principal,
    // and the read answers from it.
    let (status, written) = ecs_as(
        &router,
        &caller_key,
        "PutAccountSetting",
        json!({ "name": "awsvpcTrunking", "value": "enabled", "principalArn": own }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: a caller naming its own principal must be served, got {status} with \
         {written}"
    );
    assert_eq!(
        written["setting"]["principalArn"],
        json!(own),
        "case {case:?}: the write must report the principal it stored the setting for, got \
         {written}"
    );
    let (status, listed) = ecs_as(
        &router,
        &caller_key,
        "ListAccountSettings",
        json!({ "principalArn": own, "effectiveSettings": false }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: a read of its own principal must be served, got {status} with {listed}"
    );
    assert_eq!(
        listed["settings"][0]["value"],
        json!("enabled"),
        "case {case:?}: the read must answer with the value the write stored, got {listed}"
    );

    // A request that names NO principal is that same principal's, so it reads back the very
    // setting the write above stored.
    let (status, implied) = ecs_as(
        &router,
        &caller_key,
        "ListAccountSettings",
        json!({ "effectiveSettings": false }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: a read naming no principal must be served, got {status} with {implied}"
    );
    assert_eq!(
        implied["settings"][0]["principalArn"],
        json!(own),
        "case {case:?}: a request naming no principal is the authenticated principal's, got \
         {implied}"
    );

    // Every other principal of the account is SERVED this caller, whichever operation names it:
    // the setting held for a role or for another user is the account's record of that principal,
    // which is how an agent reads the effective opt-in of the role it registers as.
    let served: [(&str, String); 2] = [
        ("another user", user_arn("settings-outsider")),
        ("a role", format!("arn:aws:iam::{ACCOUNT}:role/deployer")),
    ];
    for (row, principal_arn) in served {
        let row_case = format!("{row} through PutAccountSetting");
        let (status, written) = ecs_as(
            &router,
            &caller_key,
            "PutAccountSetting",
            json!({
                "name": "awsvpcTrunking",
                "value": "enabled",
                "principalArn": principal_arn,
            }),
        )
        .await;
        assert_eq!(
            (status, written["setting"]["principalArn"].clone()),
            (200, json!(principal_arn)),
            "case {row_case:?}: the write must store the setting for the principal it names, \
             got {status} with {written}"
        );
        let row_case = format!("{row} through ListAccountSettings");
        let (status, listed) = ecs_as(
            &router,
            &caller_key,
            "ListAccountSettings",
            json!({ "principalArn": principal_arn, "effectiveSettings": false }),
        )
        .await;
        assert_eq!(
            (status, listed["settings"][0]["value"].clone()),
            (200, json!("enabled")),
            "case {row_case:?}: the read must answer that principal's own setting, got \
             {status} with {listed}"
        );
        let row_case = format!("{row} through DeleteAccountSetting");
        let (status, disabled) = ecs_as(
            &router,
            &caller_key,
            "DeleteAccountSetting",
            json!({ "name": "awsvpcTrunking", "principalArn": principal_arn }),
        )
        .await;
        assert_eq!(
            (status, disabled["setting"]["principalArn"].clone()),
            (200, json!(principal_arn)),
            "case {row_case:?}: the disable must report the setting it cleared for that \
             principal, got {status} with {disabled}"
        );
    }

    // The account's ROOT user is the one principal withheld from this caller, whichever
    // operation names it: its setting is the account-wide default.
    let root = format!("arn:aws:iam::{ACCOUNT}:root");
    let calls: [(&str, Value); 3] = [
        (
            "ListAccountSettings",
            json!({ "principalArn": root, "effectiveSettings": true }),
        ),
        (
            "PutAccountSetting",
            json!({ "name": "awsvpcTrunking", "value": "enabled", "principalArn": root }),
        ),
        (
            "DeleteAccountSetting",
            json!({ "name": "awsvpcTrunking", "principalArn": root }),
        ),
    ];
    for (operation, body) in calls {
        let row_case = format!("the root user through {operation}");
        let (status, answered) = ecs_as(&router, &caller_key, operation, body).await;
        assert_eq!(
            status, 400,
            "case {row_case:?}: expected the account's root user to be refused this caller, \
             got {status} with {answered}"
        );
        assert_eq!(
            refusal_of(&answered, &row_case),
            (INVALID_PARAMETER.to_string(), ROOT_ONLY_MESSAGE.to_string()),
            "case {row_case:?}: expected the sentence Amazon ECS states for it, got \
             {answered}"
        );
    }

    // ... and nothing of those refusals was stored, nor did a write for another principal land
    // under this one: the caller still holds only what it wrote for itself.
    let (status, after) = ecs_as(
        &router,
        &caller_key,
        "ListAccountSettings",
        json!({ "effectiveSettings": false }),
    )
    .await;
    assert_eq!(
        (status, after["settings"].as_array().map(Vec::len)),
        (200, Some(1)),
        "case {case:?}: a refused write must store nothing, got {status} with {after}"
    );

    // The credential this emulator publishes speaks for ONE principal too — the IAM user
    // `sts:GetCallerIdentity` reports for it — so it reaches that user's settings and every
    // other principal of the account but the root user's, exactly as the user above does:
    // carrying no identity policy is not being the root user.
    let case = "the credential this emulator publishes";
    let (status, mine) = ecs_as(
        &router,
        ACCOUNT_KEY,
        "ListAccountSettings",
        json!({ "principalArn": user_arn(EMULATOR_PRINCIPAL), "effectiveSettings": true }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: it must reach the principal it speaks for, got {status} with {mine}"
    );
    for (row, principal_arn) in [
        ("another user", user_arn("settings-outsider")),
        ("a role", format!("arn:aws:iam::{ACCOUNT}:role/deployer")),
    ] {
        let (status, answered) = ecs_as(
            &router,
            ACCOUNT_KEY,
            "ListAccountSettings",
            json!({ "principalArn": principal_arn, "effectiveSettings": true }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {row:?}: expected {principal_arn} to be served this caller too, got \
             {status} with {answered}"
        );
    }
    let (status, answered) = ecs_as(
        &router,
        ACCOUNT_KEY,
        "ListAccountSettings",
        json!({ "principalArn": root, "effectiveSettings": true }),
    )
    .await;
    assert_eq!(
        (status, refusal_of(&answered, "the root user")),
        (
            400,
            (INVALID_PARAMETER.to_string(), ROOT_ONLY_MESSAGE.to_string())
        ),
        "case {case:?}: expected the account's root user to be refused this caller too, got \
         {status} with {answered}"
    );
}
