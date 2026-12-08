// SPDX-License-Identifier: CC0-1.0

//! WHICH resources an initialization counts as established, when the account already holds
//! something under one of the names a server instance profile is filed under.
//!
//! THE RULE UNDER TEST: an initialization has established what an initialized account holds
//! only once the service that OWNS those resources reports the very resources the
//! initialization would establish — for a server instance profile, one holding the role an
//! instance assumes through it, which is the role of the profile's own name — so an account
//! holding a profile under that name bound to a role of its own, or to no role at all, has
//! not got that resource yet. An attempt that cannot establish it records nothing and is
//! answered with the modelled `ValidationException` whose sentence names which kind of
//! resource could not be created; one that CAN complete it answers the modelled empty 204
//! and leaves IAM reporting the profile holding its own role.
//!
//! The rows differ along what IAM already holds under that name — the role the service's
//! servers run under, a role of the account's own, no role at all — which is what the rule
//! generalises over: not the request (this operation carries no members) but the state the
//! attempt reads. The preconditions are reached through IAM's OWN front door, so each row
//! starts from a state a client could have put the account in.
//!
//! The sibling suite `account_initialization.rs` pins what an initialization establishes and
//! how an attempt IAM refuses is worded; `initialization_refusal_on_the_wire.rs` pins the
//! framing of that refusal. This one is about what COUNTS as already established, and it
//! drives the same shared harness.

use crate::account_initialization::{assert_refusal, assert_uninitialized, Emulator};
use service_com_amazonaws_mgn_applicationmigrationservice::state::SERVER_INSTANCE_PROFILES;

/// The status the model states for this operation's success
/// (`smithy_query(query="operation",operation="InitializeService")`: `http` code 204).
const NO_CONTENT_STATUS: u16 = 204;

/// A role of the account's OWN, under a name no initialization establishes — what a row
/// binds into a profile filed under a server profile's name.
const ACCOUNT_OWN_ROLE: &str = "a-role-this-account-created-itself";

/// The trust policy a seeded role carries: enough for IAM to hold it, and not what decides
/// anything here.
const SEEDED_TRUST_POLICY: &str = "{\"Version\":\"2012-10-17\",\"Statement\":[{\"Effect\":\
     \"Allow\",\"Principal\":{\"Service\":\"ec2.amazonaws.com\"},\"Action\":\"sts:AssumeRole\"}]}";

/// What the account already holds under the server instance profile's name.
#[derive(Debug, Clone, Copy)]
enum AlreadyHeld {
    /// A profile holding the role an instance assumes through it, as an earlier
    /// initialization leaves it.
    TheProfilesOwnRole,
    /// A profile holding a role of the account's own, which this service's servers do not
    /// run under.
    ARoleOfTheAccountsOwn,
    /// A profile holding no role, which hands an instance nothing to assume.
    NoRoleAtAll,
}

/// Put `profile` into the account's IAM through IAM's own API, holding `role` when one is
/// named.
async fn hold_instance_profile(emulator: &Emulator, profile: &str, role: Option<&str>) {
    if let Some(role) = role {
        let (status, body) = emulator
            .iam(
                "CreateRole",
                &[
                    ("RoleName", role),
                    ("AssumeRolePolicyDocument", SEEDED_TRUST_POLICY),
                ],
            )
            .await;
        assert_eq!(
            status, 200,
            "seeding role {role:?}: expected 200, got {status} with {body}"
        );
    }
    let (status, body) = emulator
        .iam("CreateInstanceProfile", &[("InstanceProfileName", profile)])
        .await;
    assert_eq!(
        status, 200,
        "seeding instance profile {profile:?}: expected 200, got {status} with {body}"
    );
    if let Some(role) = role {
        let (status, body) = emulator
            .iam(
                "AddRoleToInstanceProfile",
                &[("InstanceProfileName", profile), ("RoleName", role)],
            )
            .await;
        assert_eq!(
            status, 200,
            "binding {role:?} into {profile:?}: expected 200, got {status} with {body}"
        );
    }
}

/// RULE: only a profile holding the role of its own name is a resource the initialization
/// has established; a profile the account bound to a role of its own is not, and the
/// attempt that cannot complete it is the modelled refusal naming that kind of resource.
#[tokio::test]
async fn an_initialization_establishes_only_a_profile_holding_its_own_role() {
    // The first of the server instance profiles is the one each row seeds; the second is
    // left for the initialization to establish, so a row shows what the attempt DID manage
    // beside what it could not.
    let seeded = SERVER_INSTANCE_PROFILES
        .first()
        .expect("this service names at least one server instance profile");
    let established = SERVER_INSTANCE_PROFILES.get(1);

    // (case, what the account already holds under that name, the sentence the refusal
    // carries — `None` for a row the initialization completes)
    let rows: [(&str, AlreadyHeld, Option<&str>); 3] = [
        (
            "the profile already holds the role an instance assumes through it",
            AlreadyHeld::TheProfilesOwnRole,
            None,
        ),
        (
            "the profile holds a role of the account's own",
            AlreadyHeld::ARoleOfTheAccountsOwn,
            Some("Failed to create instance profiles"),
        ),
        (
            "the profile holds no role at all",
            AlreadyHeld::NoRoleAtAll,
            None,
        ),
    ];

    for (case, already_held, refusal) in rows {
        let emulator = Emulator::new();
        // A FIRST initialization of an account nothing has recorded, which is the position
        // every account starts in.
        emulator.withdraw_initialization();
        match already_held {
            AlreadyHeld::TheProfilesOwnRole => {
                hold_instance_profile(&emulator, seeded, Some(seeded)).await;
            }
            AlreadyHeld::ARoleOfTheAccountsOwn => {
                hold_instance_profile(&emulator, seeded, Some(ACCOUNT_OWN_ROLE)).await;
            }
            AlreadyHeld::NoRoleAtAll => hold_instance_profile(&emulator, seeded, None).await,
        }

        let answer = emulator.initialize().await;
        let held = emulator.instance_profile_roles(seeded).await;

        let Some(expected_message) = refusal else {
            assert_eq!(
                answer.status,
                NO_CONTENT_STATUS,
                "case {case:?}: expected {NO_CONTENT_STATUS}, got {} with {:?}",
                answer.status,
                answer.text()
            );
            // What the account holds under that name is now the resource an initialized
            // account holds: the profile bound to the role of its own name.
            assert_eq!(
                held.as_deref(),
                Some([(*seeded).to_string()].as_slice()),
                "case {case:?}: expected IAM to report {seeded:?} holding the role of that \
                 name, got {held:?}"
            );
            continue;
        };

        assert_refusal(case, &answer, expected_message);
        assert_uninitialized(case, &emulator).await;
        // The account's own binding is untouched: the attempt established nothing here and
        // took nothing over.
        assert_eq!(
            held.as_deref(),
            Some([ACCOUNT_OWN_ROLE.to_string()].as_slice()),
            "case {case:?}: expected {seeded:?} to still hold only {ACCOUNT_OWN_ROLE:?}, got \
             {held:?}"
        );
        // And what the attempt COULD establish it did: the other server profile holds its
        // own role, so the refusal is about the one resource that could not be created.
        if let Some(established) = established {
            let other = emulator.instance_profile_roles(established).await;
            assert_eq!(
                other.as_deref(),
                Some([(*established).to_string()].as_slice()),
                "case {case:?}: expected IAM to report {established:?} holding the role of \
                 that name, got {other:?}"
            );
        }
    }
}
