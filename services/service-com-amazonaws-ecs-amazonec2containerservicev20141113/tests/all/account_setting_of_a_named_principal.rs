// SPDX-License-Identifier: CC0-1.0

//! The account setting of a NAMED principal, driven end to end over the shared wire harness in
//! [`crate::ecs_wire`].
//!
//! THE RULE UNDER TEST: `principalArn` is "the ARN of the principal, which can be a user, role,
//! or the root user ... In order to use this parameter, you must be the root user, or the
//! principal" (`ListAccountSettings$principalArn`, and the same sentence on the write and the
//! disable). The one principal that sentence withholds is the account's ROOT user, whose setting
//! is not its own alone but the account-wide default every principal without one of its own
//! falls back to ("Modifies an account setting for all users on an account for whom no
//! individual account setting has been specified", `PutAccountSettingDefault`): a caller that is
//! not the root user naming it is refused `InvalidParameterException`. Every OTHER principal of
//! the account is reached by name — a client reads the effective setting of the role its agents
//! register as to learn that role's opt-in, which is the only way it can tell "not opted in"
//! from "may not ask".
//!
//! The rows span what the rule generalises over: the KIND of principal named (a role, an IAM
//! user, a user under a path, a principal of another partition, the account's root user), the
//! SETTING (the trunking opt-in that governs a fleet's interface density, the three-valued
//! Container Insights setting, the numeric Fargate retirement wait) and the VALUE written, each
//! read back both as that principal's own setting and as the value in effect for it.

use serde_json::{json, Value};

use crate::ecs_wire::{ok, refusal, service, ACCOUNT};

/// The sentence a call that names the account's root user from a caller that is not it is
/// refused with, and the error code it carries.
const ROOT_ONLY_MESSAGE: &str =
    "Only the root user can view or modify the account settings for another user. You do \
     not need to specify a principalArn value to change your own account settings.";

/// The error code every refusal of this surface carries.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The documented default of each setting this suite writes, from
/// `smithy_query(query="doc", shape="PutAccountSetting", member="name")` and the `$value` doc
/// beside it: the value a principal that never opted in reads.
const DOCUMENTED_DEFAULT: [(&str, &str); 3] = [
    ("awsvpcTrunking", "disabled"),
    ("containerInsights", "disabled"),
    ("fargateTaskRetirementWaitPeriod", "7"),
];

/// The one setting a `ListAccountSettings` answer reports, as `(name, value, principalArn)`.
fn only_setting(answered: &Value, case: &str) -> (String, String, String) {
    let settings = answered["settings"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        settings.len(),
        1,
        "case {case:?}: expected exactly one setting, got {answered}"
    );
    let setting = &settings[0];
    (
        setting["name"].as_str().unwrap_or_default().to_string(),
        setting["value"].as_str().unwrap_or_default().to_string(),
        setting["principalArn"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
    )
}

#[tokio::test]
async fn a_named_principal_of_the_account_reads_and_writes_its_own_setting() {
    // The principal kinds `principalArn` admits, other than the root user.
    let principals: [(&str, String); 4] = [
        ("a role", format!("arn:aws:iam::{ACCOUNT}:role/ecsInstanceRole")),
        ("an IAM user", format!("arn:aws:iam::{ACCOUNT}:user/operator")),
        (
            "a user under a path",
            format!("arn:aws:iam::{ACCOUNT}:user/team/lead"),
        ),
        (
            "a principal of another partition",
            format!("arn:aws-us-gov:iam::{ACCOUNT}:role/gov-agent"),
        ),
    ];
    // (the setting, the value written for the principal) — one opt-in toggle, the three-valued
    // setting and the numeric wait period.
    let written: [(&str, &str); 3] = [
        ("awsvpcTrunking", "enabled"),
        ("containerInsights", "enhanced"),
        ("fargateTaskRetirementWaitPeriod", "14"),
    ];

    for (kind, principal_arn) in principals {
        for (name, value) in written {
            // A fresh engine per row, so one row's writes cannot decide another's reads.
            let router = service();
            let case = format!("{kind}: {name}");

            // Before any opt-in, the value IN EFFECT for that principal is the account-wide
            // default, reported as the root user's — the read a client makes to learn the
            // principal has not opted in.
            let documented = DOCUMENTED_DEFAULT
                .iter()
                .find(|(setting, _)| *setting == name)
                .map(|(_, default)| (*default).to_string())
                .unwrap_or_else(|| panic!("case {case:?}: {name} has a documented default"));
            let before = ok(
                &router,
                "ListAccountSettings",
                json!({ "name": name, "principalArn": principal_arn, "effectiveSettings": true }),
                &case,
            )
            .await;
            assert_eq!(
                only_setting(&before, &case),
                (
                    name.to_string(),
                    documented.clone(),
                    format!("arn:aws:iam::{ACCOUNT}:root"),
                ),
                "case {case:?}: a principal that never opted in reads the account-wide \
                 default, got {before}"
            );

            // The write stores the setting FOR that principal ...
            let stored = ok(
                &router,
                "PutAccountSetting",
                json!({ "name": name, "value": value, "principalArn": principal_arn }),
                &case,
            )
            .await;
            assert_eq!(
                (
                    stored["setting"]["value"].clone(),
                    stored["setting"]["principalArn"].clone()
                ),
                (json!(value), json!(principal_arn)),
                "case {case:?}: the write must report the principal it stored the setting \
                 for, got {stored}"
            );

            // ... which is what a later reader sees, both as that principal's own setting and
            // as the value in effect for it.
            let explicit = ok(
                &router,
                "ListAccountSettings",
                json!({ "name": name, "principalArn": principal_arn, "effectiveSettings": false }),
                &case,
            )
            .await;
            assert_eq!(
                only_setting(&explicit, &case),
                (
                    name.to_string(),
                    value.to_string(),
                    principal_arn.to_string()
                ),
                "case {case:?}: the principal's own setting is what the write stored, got \
                 {explicit}"
            );
            let in_effect = ok(
                &router,
                "ListAccountSettings",
                json!({ "name": name, "principalArn": principal_arn, "effectiveSettings": true }),
                &case,
            )
            .await;
            assert_eq!(
                only_setting(&in_effect, &case),
                (
                    name.to_string(),
                    value.to_string(),
                    principal_arn.to_string()
                ),
                "case {case:?}: the principal's own setting is the one in effect for it, got \
                 {in_effect}"
            );

            // The caller that wrote it holds nothing of its own, so the write reached that
            // principal's settings and not the caller's.
            let callers_own = ok(
                &router,
                "ListAccountSettings",
                json!({ "name": name, "effectiveSettings": false }),
                &case,
            )
            .await;
            assert_eq!(
                callers_own["settings"].as_array().map(Vec::len),
                Some(0),
                "case {case:?}: a write for another principal must leave the caller holding \
                 nothing, got {callers_own}"
            );

            // And the disable takes it away again, so the account-wide default applies to that
            // principal once more.
            ok(
                &router,
                "DeleteAccountSetting",
                json!({ "name": name, "principalArn": principal_arn }),
                &case,
            )
            .await;
            let after = ok(
                &router,
                "ListAccountSettings",
                json!({ "name": name, "principalArn": principal_arn, "effectiveSettings": true }),
                &case,
            )
            .await;
            assert_eq!(
                only_setting(&after, &case),
                (
                    name.to_string(),
                    documented,
                    format!("arn:aws:iam::{ACCOUNT}:root"),
                ),
                "case {case:?}: after the disable the account-wide default is in effect again, \
                 got {after}"
            );
        }
    }
}

#[tokio::test]
async fn the_account_root_user_is_withheld_from_a_caller_that_is_not_it() {
    // The root user's setting is the account-wide default, so a caller that is not the root
    // user may neither view nor modify it — one row per operation that names a principal.
    let router = service();
    let root = format!("arn:aws:iam::{ACCOUNT}:root");
    let calls: [(&str, Value); 4] = [
        (
            "ListAccountSettings",
            json!({ "name": "awsvpcTrunking", "principalArn": root, "effectiveSettings": true }),
        ),
        (
            "ListAccountSettings",
            json!({ "principalArn": root, "effectiveSettings": false }),
        ),
        (
            "PutAccountSetting",
            json!({ "name": "containerInsights", "value": "enabled", "principalArn": root }),
        ),
        (
            "DeleteAccountSetting",
            json!({ "name": "containerInsights", "principalArn": root }),
        ),
    ];
    for (operation, body) in calls {
        let case = format!("the root user through {operation}");
        assert_eq!(
            refusal(&router, operation, body, &case).await,
            (INVALID_PARAMETER.to_string(), ROOT_ONLY_MESSAGE.to_string()),
            "case {case:?}: expected the sentence Amazon ECS states for the account's root \
             user"
        );
    }

    // Nothing of those refusals was stored: the account-wide default is still the documented
    // one, which `PutAccountSettingDefault` is the operation that changes.
    let in_effect = ok(
        &router,
        "ListAccountSettings",
        json!({ "name": "containerInsights", "effectiveSettings": true }),
        "after the refusals",
    )
    .await;
    assert_eq!(
        only_setting(&in_effect, "after the refusals").1,
        "disabled".to_string(),
        "case \"after the refusals\": a refused write must store nothing, got {in_effect}"
    );
}
