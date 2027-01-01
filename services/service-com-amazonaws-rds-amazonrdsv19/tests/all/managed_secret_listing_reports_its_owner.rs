// SPDX-License-Identifier: CC0-1.0

//! The LISTING projection of a secret RDS manages for a resource's master user password.
//!
//! THE RULE: a secret an Amazon Web Services service creates and manages for one of its own
//! resources is reported as that service's wherever Secrets Manager reports that secret — the
//! listing's own entry carries it as well as the single read does, because
//! `SecretListEntry$OwningService` is documented as "Returns the name of the service that
//! created the secret", the same fact `DescribeSecretResponse$OwningService` answers. A secret
//! the ACCOUNT created is owned by nobody and its entry carries none, which is what makes the
//! member a report about the secret rather than a constant of the listing.
//!
//! The rows differ along what the rule generalises over: who created the secret (the RDS
//! control plane, through `ManageMasterUserPassword`, and the caller, through `CreateSecret`),
//! so one listing carries both kinds at once and each entry is asserted on its own ARN.
//! `managed_secret_service_ownership.rs` asserts the same fact through `DescribeSecret`, over
//! the kinds of resource and the paths that mint such a secret.
//!
//! Secrets Manager and KMS are mounted beside the RDS service over one engine
//! ([`crate::managed_master_user_password::emulator`]), because the secret read back here is a
//! real secret of this emulator: RDS minted it through a hop dispatched into that same router.

use crate::db_instances::{call, expect_ok, text, wait_for_settle};
use crate::managed_master_user_password::{emulator, secrets_manager};

/// The cluster whose master user password RDS manages.
const CLUSTER: &str = "emu-owned-secret-listing";

/// The secret the CALLER creates beside it, which no service owns.
const CALLERS_OWN: &str = "emu-callers-own-listed-secret";

#[tokio::test]
async fn a_listing_reports_the_service_that_created_each_secret() {
    let router = emulator();

    // The managed secret: minted by the RDS control plane for the cluster's master user.
    let created = expect_ok(
        "a cluster whose master user password RDS manages",
        call(
            &router,
            "CreateDBCluster",
            &[
                ("DBClusterIdentifier", CLUSTER),
                ("Engine", "aurora-mysql"),
                ("MasterUsername", "emuadmin"),
                ("ManageMasterUserPassword", "true"),
            ],
        )
        .await,
    );
    let managed_arn = text(&created, "SecretArn");
    wait_for_settle();

    // The caller's own secret, created through Secrets Manager's own operation.
    let secrets = secrets_manager(&router);
    let callers_arn = secrets
        .create_secret()
        .name(CALLERS_OWN)
        .secret_string(r#"{"username":"emuadmin","password":"ThePassw0rd!"}"#)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!(
                "CreateSecret {CALLERS_OWN} must be served: {}",
                aws_smithy_types::error::display::DisplayErrorContext(&error)
            )
        })
        .arn()
        .unwrap_or_else(|| panic!("a created secret carries its ARN"))
        .to_string();

    let listed = secrets
        .list_secrets()
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!(
                "ListSecrets must be served: {}",
                aws_smithy_types::error::display::DisplayErrorContext(&error)
            )
        });
    let entries = listed.secret_list();

    // (case, the secret's ARN, the service the entry must name as its creator)
    for (case, arn, owner) in [
        ("the secret RDS manages", &managed_arn, Some("rds")),
        ("the secret the caller created", &callers_arn, None),
    ] {
        let entry = entries
            .iter()
            .find(|entry| entry.arn() == Some(arn.as_str()))
            .unwrap_or_else(|| {
                panic!("case {case:?}: the listing reports {arn:?}, got {entries:?}")
            });
        assert_eq!(
            entry.owning_service(),
            owner,
            "case {case:?}: expected the entry of {arn:?} to report {owner:?} as its owning \
             service, got {:?}",
            entry.owning_service()
        );
    }
}
