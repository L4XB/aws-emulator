// SPDX-License-Identifier: CC0-1.0

//! Putting a policy AWS publishes onto each KIND of IAM identity — `AttachRolePolicy`,
//! `AttachUserPolicy` and `AttachGroupPolicy` — for EVERY entry of the published
//! managed-policy catalog, end to end over the awsQuery wire.
//!
//! THE RULE UNDER TEST: an ARN in AWS's own managed-policy namespace
//! (`arn:aws:iam::aws:policy<path><name>`) that the namespace publishes resolves to that
//! policy for every operation taking a `PolicyArn`, so no attachment of one is a missing
//! entity: it is served (HTTP 200, and the identity then reports the pair) unless AWS
//! reserves the policy for the service-linked role it was written for, which is the 400
//! `PolicyNotAttachable` those operations model. The 404 `NoSuchEntity` they also model is
//! reserved for an ARN that resolves to NO policy at all, so a policy the namespace
//! publishes must never draw it — whichever identity kind the attachment addresses.
//!
//! What this emulator answers that namespace from is its catalog
//! (`state::AWS_MANAGED_POLICIES`), so an entry the catalog carries but one of the three
//! attach paths cannot resolve would report a published, attachable policy as nonexistent
//! — which reads to a client as a typo in a correct template rather than as a gap here.
//!
//! The tables span what the rule generalises over in two directions at once: the ROW is
//! every policy the catalog publishes, so every path AWS files policies under (the account
//! root, `/service-role/`, `/job-function/` and the reserved `/aws-service-role/`) and
//! every access family in it is a case rather than the handful any one flow attaches; the
//! SUITE is the identity kind the attachment addresses, one per kind, so the rule is
//! asserted on the role, user and group paths separately and each stays fast.
//! `tests/all/published_policy_attachment_span.rs` walks the catalog on the role path and
//! asserts the detach half and the absences the 404 IS reserved for;
//! `tests/all/aws_managed_policy_attachability.rs` crosses the identity kinds on two
//! entries. Neither crosses the whole catalog with the identity kind, which is what a
//! resolution defect on the user or group path would hide behind.
//!
//! Every assertion drives a `MultiServiceRouter` holding this service over one shared
//! `InMemoryEngine`, so what is under test is the HTTP behaviour (status, awsQuery error
//! code, message, XML members) a client on the socket sees, read back through the
//! identity's own attached-policy listing so an attachment is held state and not a reading
//! of the request. The awsQuery harness is the one `tests/all/user_lifecycle.rs` owns and
//! the other suites in this crate share.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_iam_awsidentitymanagementv20100508::state;

use crate::role_permissions_boundary::create_role;
use crate::user_lifecycle::{call, element, elements, error_code, router};

/// The path every fixture identity sits at: the account root. What a row varies is the
/// POLICY and the identity KIND; the depth of the identity's own path is what
/// `tests/all/published_policy_attachment_span.rs` rotates over.
const IDENTITY_PATH: &str = "/";

/// The kinds of IAM identity a managed policy can be attached to, and the operations that
/// put one on and read it back for each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IdentityKind {
    Role,
    User,
    Group,
}

impl IdentityKind {
    /// The operation that attaches a managed policy to this kind of identity.
    fn attach_action(self) -> &'static str {
        match self {
            IdentityKind::Role => "AttachRolePolicy",
            IdentityKind::User => "AttachUserPolicy",
            IdentityKind::Group => "AttachGroupPolicy",
        }
    }

    /// The operation that takes one off again.
    fn detach_action(self) -> &'static str {
        match self {
            IdentityKind::Role => "DetachRolePolicy",
            IdentityKind::User => "DetachUserPolicy",
            IdentityKind::Group => "DetachGroupPolicy",
        }
    }

    /// The operation that reports what this kind of identity carries.
    fn list_action(self) -> &'static str {
        match self {
            IdentityKind::Role => "ListAttachedRolePolicies",
            IdentityKind::User => "ListAttachedUserPolicies",
            IdentityKind::Group => "ListAttachedGroupPolicies",
        }
    }

    /// The input member every one of those operations names the identity by.
    fn name_member(self) -> &'static str {
        match self {
            IdentityKind::Role => "RoleName",
            IdentityKind::User => "UserName",
            IdentityKind::Group => "GroupName",
        }
    }

    /// How IAM spells this kind of identity in the sentence stating AWS's reservation.
    fn noun(self) -> &'static str {
        match self {
            IdentityKind::Role => "role",
            IdentityKind::User => "user",
            IdentityKind::Group => "group",
        }
    }
}

/// IAM's `PolicyNotAttachableException` message for a policy AWS reserves for the
/// service-linked role it was written for: fixed text `Cannot attach AWS reserved policy to
/// an IAM ` and `.` around the kind of identity the attachment addressed.
fn reserved_for_a_service_linked_role(kind: IdentityKind) -> String {
    format!(
        "Cannot attach AWS reserved policy to an IAM {}.",
        kind.noun()
    )
}

/// Create the identity a walk acts on: a role needs the trust policy its creation requires,
/// a user and a group only their name and path.
async fn create_identity(router: &MultiServiceRouter, kind: IdentityKind, identity: &str) {
    match kind {
        IdentityKind::Role => create_role(router, identity, IDENTITY_PATH).await,
        IdentityKind::User | IdentityKind::Group => {
            let action = match kind {
                IdentityKind::User => "CreateUser",
                _ => "CreateGroup",
            };
            let (status, body) = call(
                router,
                action,
                &[(kind.name_member(), identity), ("Path", IDENTITY_PATH)],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {identity:?}: the fixture {action} must succeed, got {status}: {body}"
            );
        }
    }
}

/// One attach call for this identity kind.
async fn attach(
    router: &MultiServiceRouter,
    kind: IdentityKind,
    identity: &str,
    policy_arn: &str,
) -> (u16, String) {
    call(
        router,
        kind.attach_action(),
        &[(kind.name_member(), identity), ("PolicyArn", policy_arn)],
    )
    .await
}

/// One detach call for this identity kind.
async fn detach(
    router: &MultiServiceRouter,
    kind: IdentityKind,
    identity: &str,
    policy_arn: &str,
) -> (u16, String) {
    call(
        router,
        kind.detach_action(),
        &[(kind.name_member(), identity), ("PolicyArn", policy_arn)],
    )
    .await
}

/// The (`PolicyArn`, `PolicyName`) pairs this identity kind's listing reports, in the order
/// it reports them.
async fn attached_pairs(
    router: &MultiServiceRouter,
    case: &str,
    kind: IdentityKind,
    identity: &str,
) -> Vec<(String, String)> {
    let action = kind.list_action();
    let (status, body) = call(router, action, &[(kind.name_member(), identity)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {action} must succeed, got {status}: {body}"
    );
    let arns = elements(&body, "PolicyArn");
    let names = elements(&body, "PolicyName");
    assert_eq!(
        arns.len(),
        names.len(),
        "case {case:?}: every reported attachment carries both members, got {arns:?} and \
         {names:?}"
    );
    arns.into_iter().zip(names).collect()
}

/// The friendly name an `arn:aws:iam::aws:policy<path><name>` ARN spells, read off the ARN
/// the client addressed the policy by rather than taken from the catalog: a managed-policy
/// ARN ends in its path and its friendly name, which is the pair a listing reports it under.
///
/// Every ARN in that namespace carries the `/` its path begins with, so an input without one
/// is not such an ARN at all and is answered whole, which the assertion then reports.
fn name_in_arn(policy_arn: &str) -> &str {
    policy_arn
        .rsplit_once('/')
        .map_or(policy_arn, |(_, name)| name)
}

/// Walk the WHOLE published catalog against one identity kind, asserting the rule in this
/// module's header for every entry.
async fn every_published_policy_resolves_for(kind: IdentityKind) {
    let router = router();
    assert!(
        state::AWS_MANAGED_POLICIES.len() >= 2,
        "the catalog must carry more than one policy for this table to span anything, got {}",
        state::AWS_MANAGED_POLICIES.len()
    );

    // One identity, reused by every row: each served row takes its attachment off again, so
    // a row always starts from an identity carrying nothing and no quota on how many
    // attachments an identity may hold is in play.
    let identity = format!("published-catalog-{}", kind.noun());
    create_identity(&router, kind, &identity).await;

    let mut served = 0usize;
    let mut reserved = 0usize;
    for entry in state::AWS_MANAGED_POLICIES {
        let arn = entry.arn();
        let attach_action = kind.attach_action();
        let case = format!("{arn} through {attach_action} on {identity:?}");

        let (status, body) = attach(&router, kind, &identity, &arn).await;

        // Whatever else this row is, it is NOT the absence the 404 is reserved for: the
        // catalog publishes this policy, so the namespace resolves it.
        assert_ne!(
            status, 404,
            "case {case:?}: a policy the published namespace carries must never be reported \
             absent, got {status}: {body}"
        );
        if status != 200 {
            assert_ne!(
                error_code(&body),
                "NoSuchEntity",
                "case {case:?}: NoSuchEntity is reserved for an ARN resolving to no policy, \
                 got {body}"
            );
        }

        if entry.is_reserved_for_service_linked_role() {
            // AWS publishes these as attachable and this emulator reports them so, but the
            // policy belongs to the one role it was written for: the refusal is about that
            // reservation, so it is the 400 the operation models in IAM's own wording.
            assert_eq!(
                status, 400,
                "case {case:?}: a policy reserved for a service-linked role must be refused \
                 400, got {status}: {body}"
            );
            assert_eq!(
                error_code(&body),
                "PolicyNotAttachable",
                "case {case:?}: expected PolicyNotAttachable, got {:?}: {body}",
                error_code(&body)
            );
            assert_eq!(
                element(&body, "Message"),
                reserved_for_a_service_linked_role(kind),
                "case {case:?}: expected the reservation's own sentence, got {:?}",
                element(&body, "Message")
            );
            reserved += 1;
            continue;
        }

        assert_eq!(
            status, 200,
            "case {case:?}: attaching a published policy to an existing identity must \
             succeed, got {status}: {body}"
        );

        // The attachment is held state: the identity's own listing reports exactly the pair
        // the request named, and nothing a refused row might have recorded.
        let carried = attached_pairs(&router, &case, kind, &identity).await;
        assert_eq!(
            carried,
            vec![(arn.clone(), name_in_arn(&arn).to_string())],
            "case {case:?}: the identity must report the pair it was given, got {carried:?}"
        );

        let detach_action = kind.detach_action();
        let (status, body) = detach(&router, kind, &identity, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: {detach_action} must succeed for the attachment the identity \
             carries, got {status}: {body}"
        );
        served += 1;
    }

    assert!(
        served > 1,
        "the catalog must carry attachable policies for this table to span anything, got \
         {served}"
    );
    assert!(
        reserved > 0,
        "the catalog must carry the policies AWS reserves for service-linked roles, so the \
         reserved rows are exercised too, got {reserved}"
    );

    // Every served row detached what it attached and every refused row recorded nothing, so
    // the identity is back to carrying nothing at all.
    let case = format!("after the whole catalog walk on {identity:?}");
    let carried = attached_pairs(&router, &case, kind, &identity).await;
    assert!(
        carried.is_empty(),
        "case {case:?}: the identity must carry nothing, got {carried:?}"
    );
}

/// RULE: no policy the published namespace carries is a missing entity for `AttachRolePolicy`
/// — every catalog entry either goes onto a role (200, the pair then reported) or is refused
/// for AWS's service-linked-role reservation (400 `PolicyNotAttachable`), never 404
/// `NoSuchEntity`.
#[tokio::test]
async fn every_published_policy_resolves_for_a_role() {
    every_published_policy_resolves_for(IdentityKind::Role).await;
}

/// RULE: the same holds for `AttachUserPolicy` — the resolution of a `PolicyArn` in AWS's
/// namespace is the catalog's, not something the user path decides for itself.
#[tokio::test]
async fn every_published_policy_resolves_for_a_user() {
    every_published_policy_resolves_for(IdentityKind::User).await;
}

/// RULE: and for `AttachGroupPolicy`, the third identity kind a managed policy can be put on.
#[tokio::test]
async fn every_published_policy_resolves_for_a_group() {
    every_published_policy_resolves_for(IdentityKind::Group).await;
}
