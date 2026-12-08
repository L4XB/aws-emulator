// SPDX-License-Identifier: CC0-1.0

//! Putting a policy AWS publishes onto a role and taking it off again —
//! `AttachRolePolicy` and `DetachRolePolicy` — over the awsQuery wire, for EVERY policy
//! the `arn:aws:iam::aws:policy/` namespace is known to publish.
//!
//! THE RULE UNDER TEST: a policy that namespace publishes exists in every account, so an
//! attachment addressed by the ARN it is published at is served — HTTP 200 with an empty
//! result — and the role then reports that (`PolicyArn`, `PolicyName`) pair until a detach
//! of the same ARN is served the same way. The 404 `NoSuchEntity` both operations model is
//! reserved for the two absences they are each about: a `RoleName` the account holds no
//! role under, for either call, and for the attach a `PolicyArn` that resolves to no
//! policy, for the detach a policy the named role does not CARRY — which is why a detach
//! is refused for a published policy that was never attached, and not because of anything
//! about the namespace. The one refusal a published, existing policy on an existing role
//! can draw is AWS's reservation of the policies it files under the service-linked-role
//! path, which is a 400 `PolicyNotAttachable` and never a missing entity.
//!
//! The tables span what the rule generalises over: the first walks the WHOLE published
//! catalog, one row per policy, so every path AWS files policies under (the account root,
//! `/service-role/`, `/job-function/` and the reserved `/aws-service-role/`) and every
//! family in it is exercised rather than the policies one flow attaches; the role each row
//! uses rotates over the account root and two nested role paths. The second spans the
//! absences the 404 is reserved for, per operation.
//!
//! Every assertion drives a `MultiServiceRouter` holding this service over one shared
//! `InMemoryEngine`, so what is under test is the HTTP behaviour (status, awsQuery error
//! code, message, XML members) a client on the socket sees, read back through
//! `ListAttachedRolePolicies` so an attachment is held state and not a reading of the
//! request. The awsQuery harness is the one `tests/all/user_lifecycle.rs` owns and the
//! other suites in this crate share.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_iam_awsidentitymanagementv20100508::state;

use crate::role_permissions_boundary::create_role;
use crate::user_lifecycle::{call, element, elements, error_code, router};

/// The role paths the rows of the catalog walk rotate over: the account root, a
/// one-segment path and a nested one, so the rule is exercised on more than one depth of
/// the role an attachment is made on.
const ROLE_PATHS: [&str; 3] = ["/", "/eng/", "/eng/tools/"];

/// IAM's `NoSuchEntityException` message for a role name the account holds no role under:
/// fixed text `The role with name ` and ` cannot be found.` around the name the request
/// supplied.
fn role_not_found(role_name: &str) -> String {
    format!("The role with name {role_name} cannot be found.")
}

/// IAM's `NoSuchEntityException` message for a policy an ATTACHMENT resolves nothing
/// under: fixed text `Policy ` and ` does not exist or is not attachable.` around the ARN
/// the request supplied.
fn not_attachable(policy_arn: &str) -> String {
    format!("Policy {policy_arn} does not exist or is not attachable.")
}

/// IAM's `NoSuchEntityException` message for a policy the addressed entity does not carry:
/// fixed text `Policy ` and ` was not found.` around the ARN the request supplied.
fn policy_not_found(policy_arn: &str) -> String {
    format!("Policy {policy_arn} was not found.")
}

/// IAM's `PolicyNotAttachableException` message for a policy AWS reserves for the
/// service-linked role it was written for: fixed text `Cannot attach AWS reserved policy to
/// an IAM ` and `.` around the kind of identity the attachment addressed.
fn reserved_for_a_service_linked_role() -> String {
    "Cannot attach AWS reserved policy to an IAM role.".to_string()
}

/// One `AttachRolePolicy` call.
async fn attach(
    router: &MultiServiceRouter,
    role_name: &str,
    policy_arn: &str,
) -> (u16, String) {
    call(
        router,
        "AttachRolePolicy",
        &[("RoleName", role_name), ("PolicyArn", policy_arn)],
    )
    .await
}

/// One `DetachRolePolicy` call.
async fn detach(
    router: &MultiServiceRouter,
    role_name: &str,
    policy_arn: &str,
) -> (u16, String) {
    call(
        router,
        "DetachRolePolicy",
        &[("RoleName", role_name), ("PolicyArn", policy_arn)],
    )
    .await
}

/// The (`PolicyArn`, `PolicyName`) pairs `ListAttachedRolePolicies` reports for
/// `role_name`, in the order it reports them.
async fn attached_pairs(
    router: &MultiServiceRouter,
    case: &str,
    role_name: &str,
) -> Vec<(String, String)> {
    let (status, body) = call(
        router,
        "ListAttachedRolePolicies",
        &[("RoleName", role_name)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListAttachedRolePolicies must succeed, got {status}: {body}"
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
/// a client addresses the policy by rather than taken from the catalog: a managed policy
/// ARN ends in its path and its friendly name, which is the pair a listing reports it
/// under.
fn name_in_arn(policy_arn: &str) -> &str {
    policy_arn
        .rsplit('/')
        .next()
        .expect("a managed policy ARN carries at least one '/'")
}

/// RULE: every policy the published namespace carries goes onto an existing role by the ARN
/// AWS publishes it at and comes off again — 200 each way, the pair reported in between and
/// gone afterwards — except for the policies AWS reserves for a service-linked role, whose
/// attachment is the 400 `PolicyNotAttachable` the operation models. No row is a missing
/// entity, whatever path or family the policy is published under.
#[tokio::test]
async fn every_published_policy_attaches_to_a_role_and_detaches_again() {
    let router = router();
    assert!(
        state::AWS_MANAGED_POLICIES.len() >= 2,
        "the catalog must carry more than one policy for this table to span anything, got {}",
        state::AWS_MANAGED_POLICIES.len()
    );

    // One role per role path, each reused across the rows that land on it: every row
    // detaches what it attached, so a row always starts from a role carrying nothing.
    let mut role_names = Vec::new();
    for (ordinal, path) in ROLE_PATHS.iter().enumerate() {
        let role_name = format!("published-grant-holder-{ordinal}");
        create_role(&router, &role_name, path).await;
        role_names.push(role_name);
    }

    let mut attached_rows = 0usize;
    let mut reserved_rows = 0usize;
    for (ordinal, entry) in state::AWS_MANAGED_POLICIES.iter().enumerate() {
        let arn = entry.arn();
        let role_name = &role_names[ordinal % role_names.len()];
        let case = format!("{arn} on {role_name}");

        if entry.is_reserved_for_service_linked_role() {
            // AWS publishes these as attachable and this emulator reports them so, but the
            // policy belongs to the one role it was written for: the refusal is about the
            // reservation, so it is the 400 the operation models and the role is left
            // carrying nothing.
            let (status, body) = attach(&router, role_name, &arn).await;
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
                reserved_for_a_service_linked_role(),
                "case {case:?}: expected the reservation's own sentence, got {:?}",
                element(&body, "Message")
            );
            let carried = attached_pairs(&router, &case, role_name).await;
            assert!(
                carried.is_empty(),
                "case {case:?}: a refused attach must record nothing on the role, got \
                 {carried:?}"
            );
            reserved_rows += 1;
            continue;
        }

        let (status, body) = attach(&router, role_name, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: attaching a published policy to an existing role must succeed, \
             got {status}: {body}"
        );

        let carried = attached_pairs(&router, &case, role_name).await;
        assert_eq!(
            carried,
            vec![(arn.clone(), name_in_arn(&arn).to_string())],
            "case {case:?}: the role must report the pair it was given, got {carried:?}"
        );

        // A policy is either attached or it is not, so attaching the same one again leaves
        // the role exactly as it is.
        let (status, body) = attach(&router, role_name, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: re-attaching the policy the role already carries must succeed, \
             got {status}: {body}"
        );
        let carried = attached_pairs(&router, &case, role_name).await;
        assert_eq!(
            carried.len(),
            1,
            "case {case:?}: the role must carry the policy once, got {carried:?}"
        );

        let (status, body) = detach(&router, role_name, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DetachRolePolicy must succeed for the attachment the role \
             carries, got {status}: {body}"
        );
        let carried = attached_pairs(&router, &case, role_name).await;
        assert!(
            carried.is_empty(),
            "case {case:?}: the detach must leave the role carrying nothing, got {carried:?}"
        );
        attached_rows += 1;
    }

    assert!(
        attached_rows > 1,
        "the catalog must carry attachable policies for this table to span anything, got \
         {attached_rows}"
    );
    assert!(
        reserved_rows > 0,
        "the catalog must carry the policies AWS reserves for service-linked roles, so the \
         reserved row is exercised too, got {reserved_rows}"
    );
}

/// One row of the absences the 404 is reserved for: the call, what it addresses and the
/// sentence IAM states.
struct MissingEntity {
    case: &'static str,
    action: &'static str,
    role_name: String,
    policy_arn: String,
    message: String,
}

/// RULE: the 404 `NoSuchEntity` both operations model is reserved for the absence each is
/// about — a `RoleName` the account holds no role under, for either call; a `PolicyArn`
/// resolving to no policy, for the attach; and a policy the named role does not carry, for
/// the detach, which resolves the ATTACHMENT and so refuses a published policy that was
/// never attached just as it refuses one addressed by an ARN naming nothing.
#[tokio::test]
async fn the_missing_entity_is_the_one_each_call_addresses() {
    let router = router();
    // The role every row that needs an EXISTING role addresses, carrying nothing.
    let held_role = "published-grant-absences";
    create_role(&router, held_role, ROLE_PATHS[0]).await;
    // A name the account holds no role under, spelled in the `^[\w+=,.@-]+$` alphabet
    // `roleNameType` admits.
    let absent_role = "published-grant-no.such_role+1";

    // Published ARNs spanning the paths AWS files policies under, so no row is tied to one
    // family. SOURCE: `state::AWS_MANAGED_POLICIES`, the entries of this emulator's
    // published catalog, read for their path rather than named literally.
    let published: Vec<String> = ["/", "/service-role/", "/job-function/"]
        .iter()
        .map(|path| {
            state::AWS_MANAGED_POLICIES
                .iter()
                .find(|entry| entry.path == *path)
                .unwrap_or_else(|| panic!("the catalog must publish a policy at {path:?}"))
                .arn()
        })
        .collect();
    // An ARN in the same namespace that resolves to NO policy: a name the catalog publishes
    // nothing under.
    let unpublished = "arn:aws:iam::aws:policy/NoPolicyIsPublishedUnderThisName";

    let mut rows = Vec::new();
    for arn in &published {
        for action in ["AttachRolePolicy", "DetachRolePolicy"] {
            rows.push(MissingEntity {
                case: "a role name the account holds no role under",
                action,
                role_name: absent_role.to_string(),
                policy_arn: arn.clone(),
                message: role_not_found(absent_role),
            });
        }
        // The detach resolves what the ROLE carries, so a published policy the role was
        // never given is the policy that is missing — the same sentence as for an ARN
        // naming nothing at all, because what such a request addresses is that policy.
        rows.push(MissingEntity {
            case: "a published policy the role does not carry",
            action: "DetachRolePolicy",
            role_name: held_role.to_string(),
            policy_arn: arn.clone(),
            message: policy_not_found(arn),
        });
    }
    rows.push(MissingEntity {
        case: "an attachment of an ARN that resolves to no policy",
        action: "AttachRolePolicy",
        role_name: held_role.to_string(),
        policy_arn: unpublished.to_string(),
        message: not_attachable(unpublished),
    });
    rows.push(MissingEntity {
        case: "a detachment of an ARN that resolves to no policy",
        action: "DetachRolePolicy",
        role_name: held_role.to_string(),
        policy_arn: unpublished.to_string(),
        message: policy_not_found(unpublished),
    });

    for row in &rows {
        let case = format!("{} ({})", row.case, row.action);
        let (status, body) = call(
            &router,
            row.action,
            &[
                ("RoleName", row.role_name.as_str()),
                ("PolicyArn", row.policy_arn.as_str()),
            ],
        )
        .await;
        assert_eq!(
            status, 404,
            "case {case:?}: an absence this call is about must answer 404, got {status}: \
             {body}"
        );
        assert_eq!(
            error_code(&body),
            "NoSuchEntity",
            "case {case:?}: expected NoSuchEntity, got {:?}: {body}",
            error_code(&body)
        );
        assert_eq!(
            element(&body, "Message"),
            row.message,
            "case {case:?}: expected {:?}, got {:?}",
            row.message,
            element(&body, "Message")
        );
    }

    // Nothing above was served, so the role that exists still carries nothing.
    let carried = attached_pairs(&router, "the held role", held_role).await;
    assert!(
        carried.is_empty(),
        "case \"the held role\": a refused call must record nothing, got {carried:?}"
    );
}
