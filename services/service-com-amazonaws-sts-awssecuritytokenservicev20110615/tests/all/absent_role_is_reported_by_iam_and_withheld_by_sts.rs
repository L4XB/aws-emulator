// SPDX-License-Identifier: CC0-1.0

//! One role ARN, two services: STS never says whether the role EXISTS, IAM always does.
//!
//! RULE: a request that asks STS to vend credentials for a role ARN the account's IAM records
//! do not resolve is refused as an AUTHORIZATION failure — `AccessDenied`, HTTP 403, worded as
//! the principal, the action and the resource — and nothing is minted, while IAM, the service
//! that OWNS the role, answers for that same name with its own modelled `NoSuchEntity` (HTTP
//! 404) naming it. The refusal ends exactly when IAM holds a role whose ARN the request names
//! and whose trust policy admits the caller, and resumes when that record goes away again —
//! which is what makes "retry the `AccessDenied` until the grant is in place" a decidable
//! contract for a client rather than a sleep: the client tells "not yet" from "never" by asking
//! the two services separately.
//!
//! The rows differ along what the rule generalises over: WHY the ARN resolves to nothing (never
//! created, created and then deleted, held under another path than the ARN names) and the path
//! the ARN embeds.
//!
//! IAM is mounted beside this service on one shared engine, as the router mounts them: every
//! role, its trust policy and each delete are written through IAM's own operations, so both
//! answers read what those calls stored. The WORDING of the refusal and the classes of absence
//! it covers are [`super::absent_role_assume_refusal`]'s rows; what this suite adds is the
//! disagreement between the two services about the same name at the same instant, and that the
//! refusal terminates and resumes with the record.
//!
//! Relocated here from the router's own test target, which links every service crate: the rule
//! needs these two alone, and this crate's test target links those two.

use super::sts_sessions::{
    call, element, emulator_account, emulator_with_iam, iam_fixture, member, query,
    trust_policy_for, IAM_API_VERSION, IAM_SIGNING_NAME, LONG_TERM_KEY,
};

/// Phrases that would DISCLOSE the role's non-existence. None of them may appear in an STS
/// answer, whichever kind of absence produced it.
const DISCLOSURES: &[&str] = &[
    "NoSuchEntity",
    "cannot be found",
    "does not exist",
    "NotFound",
    "ResourceNotFound",
];

/// Why the role ARN under test resolves to no role.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Absence {
    /// The account never held a role of that name.
    NeverCreated,
    /// The account held it and `iam:DeleteRole` removed it.
    Deleted,
    /// The account holds a role of that name, but under a different path — so the ARN the
    /// request names is no role's ARN.
    HeldUnderAnotherPath,
}

/// The session name every assume below is made under.
const SESSION_NAME: &str = "absent-role-probe";

/// RULE as stated in the module docs, over the three kinds of absence.
#[tokio::test]
async fn an_absent_role_is_refused_by_sts_and_reported_absent_by_iam() {
    let account = emulator_account();
    // (case, the role name, the path its ARN embeds, why it resolves to nothing)
    let rows: [(&str, &str, &str, Absence); 4] = [
        (
            "a role that was never created",
            "never-created",
            "/",
            Absence::NeverCreated,
        ),
        (
            "a never-created role under a path",
            "never-created-pathed",
            "/engineering/",
            Absence::NeverCreated,
        ),
        (
            "a role the account created and then deleted",
            "created-then-deleted",
            "/",
            Absence::Deleted,
        ),
        (
            "a role of that name held under another path than the ARN names",
            "held-elsewhere",
            "/",
            Absence::HeldUnderAnotherPath,
        ),
    ];

    for (case, role_name, path, absence) in rows {
        // A fresh emulator per row, so no row's records decide another's answer.
        let (router, _engine) = emulator_with_iam();
        let trust = trust_policy_for(
            &format!("arn:aws:iam::{account}:root"),
            &["sts:AssumeRole"],
        );
        let requested = format!("arn:aws:iam::{account}:role{path}{role_name}");

        // Put the account's IAM records into the state this row is about.
        match absence {
            Absence::NeverCreated => {}
            Absence::Deleted => {
                create_role(&router, case, role_name, path, &trust).await;
                delete_role(&router, case, role_name).await;
            }
            Absence::HeldUnderAnotherPath => {
                create_role(&router, case, role_name, "/service-role/", &trust).await;
            }
        }

        // IAM's answer about the NAME: the owning service discloses exactly what STS withholds.
        let (status, body) = query(
            &router,
            LONG_TERM_KEY,
            IAM_SIGNING_NAME,
            IAM_API_VERSION,
            "GetRole",
            &[("RoleName", role_name.to_string())],
        )
        .await;
        if absence == Absence::HeldUnderAnotherPath {
            assert_eq!(
                status, 200,
                "case {case:?}: IAM holds a role of that name, so GetRole must report it, got \
                 {status} {body}"
            );
        } else {
            assert_eq!(
                (status, element(&body, "Code").as_deref()),
                (404, Some("NoSuchEntity")),
                "case {case:?}: expected a 404 NoSuchEntity from the service that owns the role, \
                 got {status} {body}"
            );
            assert_eq!(
                element(&body, "Message").as_deref(),
                Some(format!("The role with name {role_name} cannot be found.").as_str()),
                "case {case:?}: the not-found message must name the role asked for, got {body}"
            );
        }

        // STS's answer about the ARN: an authorization refusal that says nothing about
        // existence, and no credential.
        let (status, body) = assume(&router, &requested).await;
        assert_eq!(
            (status, element(&body, "Code").as_deref()),
            (403, Some("AccessDenied")),
            "case {case:?}: expected a 403 AccessDenied from AssumeRole on an ARN that resolves \
             to no role, got {status} {body}"
        );
        for disclosure in DISCLOSURES {
            assert!(
                !body.contains(disclosure),
                "case {case:?}: STS must not disclose the role's non-existence, but its answer \
                 carries {disclosure:?}: {body}"
            );
        }
        for minted in ["AccessKeyId", "SessionToken", "AssumedRoleId"] {
            assert!(
                element(&body, minted).is_none(),
                "case {case:?}: a refused assume must mint nothing, but the answer carries \
                 <{minted}>: {body}"
            );
        }

        // The retry contract terminates: once IAM holds the role the ARN names, with a trust
        // policy admitting the caller, the very same call succeeds and the session carries the
        // role id IAM issued.
        if absence == Absence::HeldUnderAnotherPath {
            delete_role(&router, case, role_name).await;
        }
        let created = create_role(&router, case, role_name, path, &trust).await;
        assert_eq!(
            created.0, requested,
            "case {case:?}: expected CreateRole to report the ARN the refused request named, got \
             {:?}",
            created.0
        );
        let (status, body) = assume(&router, &requested).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the assume to be served once IAM holds the role, got \
             {status} {body}"
        );
        assert_eq!(
            member(case, &body, "AssumedRoleId"),
            format!("{}:{SESSION_NAME}", created.1),
            "case {case:?}: the minted session must carry the role id IAM holds, got {body}"
        );

        // And it resumes: the grant is gone with the record, so the client is back to the refusal
        // it was retrying — the same answer, never a not-found.
        delete_role(&router, case, role_name).await;
        let (status, body) = assume(&router, &requested).await;
        assert_eq!(
            (status, element(&body, "Code").as_deref()),
            (403, Some("AccessDenied")),
            "case {case:?}: expected a 403 AccessDenied once the role is gone again, got {status} \
             {body}"
        );
    }
}

/// `sts:AssumeRole` on `role_arn`, as the long-term caller.
async fn assume(
    router: &smithy_server_runtime::MultiServiceRouter,
    role_arn: &str,
) -> (u16, String) {
    call(
        router,
        LONG_TERM_KEY,
        "AssumeRole",
        &[
            ("RoleArn", role_arn.to_string()),
            ("RoleSessionName", SESSION_NAME.to_string()),
        ],
    )
    .await
}

/// Create one role through IAM's own wire and answer the `Arn` and `RoleId` it reported.
async fn create_role(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    role_name: &str,
    path: &str,
    trust: &str,
) -> (String, String) {
    let body = iam_fixture(
        router,
        LONG_TERM_KEY,
        case,
        "CreateRole",
        &[
            ("RoleName", role_name.to_string()),
            ("Path", path.to_string()),
            ("AssumeRolePolicyDocument", trust.to_string()),
        ],
    )
    .await;
    (member(case, &body, "Arn"), member(case, &body, "RoleId"))
}

/// Delete one role through IAM's own wire.
async fn delete_role(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    role_name: &str,
) {
    iam_fixture(
        router,
        LONG_TERM_KEY,
        case,
        "DeleteRole",
        &[("RoleName", role_name.to_string())],
    )
    .await;
}
