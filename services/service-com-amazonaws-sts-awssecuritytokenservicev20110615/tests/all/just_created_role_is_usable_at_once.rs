// SPDX-License-Identifier: CC0-1.0

//! WHEN a freshly created IAM role takes effect, on an emulator that VERIFIES request
//! signatures.
//!
//! The rule under test: **a role is usable the moment IAM creates it — a session of it minted by
//! `sts:AssumeRole` signs a request that is answered on the FIRST attempt, and what that answer
//! is comes from the permissions in force on that role and nothing else.** There is no settling
//! span between the create and the mint, and none between the mint and the first call: "the
//! temporary security credentials ... can be used to make API calls to any Amazon Web Services
//! service with the following exception" (`AssumeRole`) says what a session may do, not when it
//! starts being able to do it, and `Role$RoleId` is minted by the create itself. So a client that
//! creates a role, assumes it and calls with the session it got back needs no retry and no
//! backoff — which is what every provisioning sequence that hands work to a just-created role
//! rests on (a stack's instance profile, a replication rule's role, a pipeline's service role).
//!
//! Each row makes exactly ONE signed call with the minted session, so a row that passes passes on
//! the first attempt: nothing here loops, and a row that needed a second call could not be
//! written without changing the suite.
//!
//! The rows differ along what the rule generalises over: whether the role's own document allows
//! the call it then makes (so the verdict is the ROLE's permissions and not the readiness), and
//! whether the role is the first the account holds or one created after another role's session is
//! already in use — so nothing here depends on an empty account or on a single role.
//!
//! Both services on one shared engine, with request authentication ON: IAM holds the role and its
//! documents, STS mints the credential, and the emulator's own verifier is what the signature is
//! checked against. The signer, the signed callers and the account's published credential are the
//! ones [`super::role_deletion_withdraws_its_credentials`] keeps, so both suites drive the
//! emulator through one signer.

use std::sync::Arc;

use service_com_amazonaws_iam_awsidentitymanagementv20100508 as iam;
use service_com_amazonaws_sts_awssecuritytokenservicev20110615 as sts;
use smithy_server_runtime::MultiServiceRouter;

use super::role_deletion_withdraws_its_credentials::{iam_call, sts_call, Signer};
use super::sts_sessions::{emulator_account, member};

/// The IAM operation each row's session calls once, and the action a row's document allows (or
/// does not).
const LIST_USERS: &str = "ListUsers";
const LIST_USERS_ACTION: &str = "iam:ListUsers";

/// What IAM answers a signed call the calling principal's documents do not allow.
const DENIED: &str = "AccessDenied";

/// One row: the role it creates, what its inline document allows, and whether the one call the
/// minted session then makes must be served.
struct Row {
    case: &'static str,
    role_name: &'static str,
    /// The action its inline policy allows, or `None` for a role carrying no policy at all.
    allows: Option<&'static str>,
    served: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "the first role the account holds, allowed the call it makes",
        role_name: "ReadyRoleAllowed",
        allows: Some(LIST_USERS_ACTION),
        served: true,
    },
    Row {
        case: "a role allowed every action of the service",
        role_name: "ReadyRoleWildcard",
        allows: Some("iam:*"),
        served: true,
    },
    Row {
        case: "a role carrying no document, which is ready and allowed nothing",
        role_name: "ReadyRoleBare",
        allows: None,
        served: false,
    },
    Row {
        case: "a role allowed another action entirely",
        role_name: "ReadyRoleElsewhere",
        allows: Some("iam:ListRoles"),
        served: false,
    },
];

/// The trust document the account's own credential can assume.
fn trust_document() -> String {
    let account = emulator_account();
    format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Principal":{{"AWS":"arn:aws:iam::{account}:root"}},"Action":"sts:AssumeRole"}}]}}"#
    )
}

/// An identity document allowing `action` on everything.
fn allowing(action: &str) -> String {
    format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Action":"{action}","Resource":"*"}}]}}"#
    )
}

/// RULE: a role created now is assumable now, and the one call its minted session signs is
/// answered on the first attempt by that role's own permissions.
#[tokio::test]
async fn a_just_created_role_is_usable_on_the_first_signed_call() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The emulator serves traffic with every request signature verified, which is the only way
    // a minted session's own credential is exercised at all.
    router.set_request_authentication(true);
    router.register_service(iam::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(sts::EmulatedService::new(Arc::clone(&engine)));
    let account = Signer::published();

    for row in ROWS {
        let case = row.case;
        let (status, body) = iam_call(
            &router,
            &account,
            "CreateRole",
            &[
                ("RoleName", row.role_name.to_string()),
                ("AssumeRolePolicyDocument", trust_document()),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateRole must succeed, got {status}: {body}"
        );
        let role_id = member(case, &body, "RoleId");
        assert!(
            !role_id.is_empty(),
            "case {case:?}: the create must mint the role's own id, got {body}"
        );
        if let Some(action) = row.allows {
            let (status, body) = iam_call(
                &router,
                &account,
                "PutRolePolicy",
                &[
                    ("RoleName", row.role_name.to_string()),
                    ("PolicyName", "the-one-grant".to_string()),
                    ("PolicyDocument", allowing(action)),
                ],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: PutRolePolicy must succeed, got {status}: {body}"
            );
        }

        // The mint, with nothing in between: the role is assumed as soon as it exists.
        let (status, body) = sts_call(
            &router,
            &account,
            "AssumeRole",
            &[
                (
                    "RoleArn",
                    format!("arn:aws:iam::{}:role/{}", emulator_account(), row.role_name),
                ),
                ("RoleSessionName", "readiness".to_string()),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a role that exists must be assumable at once, got {status}: {body}"
        );
        let session = Signer {
            access_key_id: member(case, &body, "AccessKeyId"),
            secret_access_key: member(case, &body, "SecretAccessKey"),
            session_token: Some(member(case, &body, "SessionToken")),
        };

        // ...and the ONE call that session signs is answered now, by the role's permissions.
        let (status, answered) = iam_call(&router, &session, LIST_USERS, &[]).await;
        if row.served {
            assert_eq!(
                status, 200,
                "case {case:?}: the session's first signed call must be served, got {status}: \
                 {answered}"
            );
        } else {
            assert_eq!(
                status, 403,
                "case {case:?}: a call the role is not allowed must be denied, got {status}: \
                 {answered}"
            );
            assert!(
                answered.contains(DENIED),
                "case {case:?}: expected the authorization refusal {DENIED}, got {answered}"
            );
        }
    }
}
