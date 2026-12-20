// SPDX-License-Identifier: CC0-1.0

//! What a role's TRUST policy decides when it bounds WHEN the role may be assumed.
//!
//! RULE: every request answers the instant it is decided at — "`aws:CurrentTime` — the date
//! and time of the request" and "`aws:EpochTime` — the date and time of the request in epoch
//! or Unix time" (AWS General Reference, *Global condition context keys*) — so a trust
//! policy clause over either key is decided from the clock: a bound the instant of the call
//! satisfies admits the assume, and one it does not withholds it. A clause stating a value
//! the operator's own type cannot read (a word where a date or a number belongs) is
//! satisfied by no instant at all, so the role can be assumed at no time, which is what
//! IAM Access Analyzer's type-mismatch findings warn a trust policy's author about.
//!
//! The rows differ along what the rule generalises over: the operator family reading the key
//! (the date comparisons, the numeric comparisons, the existence test), which side of the
//! instant the bound falls on, which of the two keys carries it, and whether the value names
//! a point in time at all.
//!
//! No row depends on how fast the host runs: each bound is an hour away from the instant of
//! the call, so which side of it the call falls on cannot turn on the time a call takes.
//!
//! IAM is mounted beside this service on one shared engine, as the router mounts them: the
//! role and its trust policy are written through IAM's own operations, so the decision is
//! taken against a role this account really holds.

use super::sts_sessions::{call, element, emulator_account, emulator_with_iam, member, now_secs, query};

/// IAM's awsQuery API version and signing name, for the setup calls.
const IAM_API_VERSION: &str = "2010-05-08";
const IAM_SIGNING_NAME: &str = "iam";

/// The access key id every call is made with: the account's own credential, which no
/// identity-based document bounds.
const ACCOUNT_KEY: &str = "AKIDEMULATORREQUESTTIME";

/// An hour, in seconds: how far from the instant of the call every bound below is set.
const AN_HOUR: i64 = 3_600;

/// One IAM awsQuery call as the account.
async fn iam_call(
    router: &smithy_server_runtime::MultiServiceRouter,
    action: &str,
    params: &[(&str, String)],
) -> (u16, String) {
    query(
        router,
        ACCOUNT_KEY,
        IAM_SIGNING_NAME,
        IAM_API_VERSION,
        action,
        params,
    )
    .await
}

/// An ISO-8601 instant as a date clause names one.
fn stated(secs: i64) -> String {
    ::aws_smithy_types::DateTime::from_secs(secs)
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .expect("an instant renders as ISO-8601")
}

/// A trust policy admitting this account's own principals, narrowed by `condition`.
fn trust(condition: &str) -> String {
    format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Principal":{{"AWS":"arn:aws:iam::{}:root"}},"Action":["sts:AssumeRole"],"Condition":{condition}}}]}}"#,
        emulator_account()
    )
}

/// One row: the clause the trust policy's grant is narrowed by, and whether the assume is
/// admitted.
struct Row {
    case: &'static str,
    /// The `Condition` block, built from the instant of the call where it states one.
    condition: String,
    admitted: bool,
}

/// RULE: see the module docs.
#[tokio::test]
async fn a_trust_policy_bound_by_the_instant_of_the_call_is_decided_from_the_clock() {
    let (router, _engine) = emulator_with_iam();
    let now = now_secs();
    let rows = vec![
        Row {
            case: "a date bound an hour ahead of the call",
            condition: format!(
                r#"{{"DateLessThan":{{"aws:CurrentTime":"{}"}}}}"#,
                stated(now + AN_HOUR)
            ),
            admitted: true,
        },
        Row {
            case: "a date bound requiring the call to be later still",
            condition: format!(
                r#"{{"DateGreaterThan":{{"aws:CurrentTime":"{}"}}}}"#,
                stated(now + AN_HOUR)
            ),
            admitted: false,
        },
        Row {
            case: "a date bound an hour behind the call",
            condition: format!(
                r#"{{"DateGreaterThan":{{"aws:CurrentTime":"{}"}}}}"#,
                stated(now - AN_HOUR)
            ),
            admitted: true,
        },
        Row {
            case: "an epoch bound an hour ahead of the call",
            condition: format!(
                r#"{{"NumericLessThan":{{"aws:EpochTime":{}}}}}"#,
                now + AN_HOUR
            ),
            admitted: true,
        },
        Row {
            case: "an epoch bound an hour behind the call",
            condition: format!(
                r#"{{"NumericLessThan":{{"aws:EpochTime":{}}}}}"#,
                now - AN_HOUR
            ),
            admitted: false,
        },
        Row {
            case: "an epoch bound given a word, which names no figure",
            condition: r#"{"NumericLessThan":{"aws:EpochTime":"next-century"}}"#.to_string(),
            admitted: false,
        },
        Row {
            case: "a date bound given a word, which names no instant",
            condition: r#"{"DateLessThan":{"aws:CurrentTime":"someday"}}"#.to_string(),
            admitted: false,
        },
        Row {
            case: "an existence test asking whether the call answers for the key",
            condition: r#"{"Null":{"aws:CurrentTime":"false"}}"#.to_string(),
            admitted: true,
        },
        Row {
            case: "an existence test asking whether the key is absent",
            condition: r#"{"Null":{"aws:EpochTime":"true"}}"#.to_string(),
            admitted: false,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let role_name = format!("RequestTimeProbe{index}");
        let (status, body) = iam_call(
            &router,
            "CreateRole",
            &[
                ("RoleName", role_name.clone()),
                ("AssumeRolePolicyDocument", trust(&row.condition)),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateRole must succeed, got {status}: {body}"
        );
        let role_arn = member(case, &body, "Arn");

        let (status, body) = call(
            &router,
            ACCOUNT_KEY,
            "AssumeRole",
            &[
                ("RoleArn", role_arn.clone()),
                ("RoleSessionName", "request-time".to_string()),
            ],
        )
        .await;
        if row.admitted {
            assert_eq!(
                status, 200,
                "case {case:?}: the bound the call satisfies must admit the assume, got \
                 {status}: {body}"
            );
            assert!(
                !member(case, &body, "AccessKeyId").is_empty(),
                "case {case:?}: an admitted assume mints a credential, got {body}"
            );
        } else {
            assert_eq!(
                status, 403,
                "case {case:?}: a bound the call does not satisfy must withhold the assume, got \
                 {status}: {body}"
            );
            assert_eq!(
                element(&body, "Code").as_deref(),
                Some("AccessDenied"),
                "case {case:?}: expected the AccessDenied code, got {body}"
            );
        }
    }
}
