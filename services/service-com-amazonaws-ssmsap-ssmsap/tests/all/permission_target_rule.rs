// SPDX-License-Identifier: CC0-1.0

//! The ONE rule the three resource-permission calls admit their target by, driven over
//! the wire through all three of them.
//!
//! The rule pinned here: whether a `ResourceArn` names a SAP HANA database of this
//! account and Region is decided in ONE place, which also WORDS the refusal — so
//! `PutResourcePermission`, `GetResourcePermission` and `DeleteResourcePermission` serve
//! exactly the same ARNs and refuse exactly the same ARNs with the same modelled
//! `ValidationException` (HTTP 400) sentence, differing only in whether the refusal
//! attributes the value to the input member it is about (the grant does, the read and the
//! revocation state the condition alone). A call that resolved its target through a
//! different predicate, or worded its refusal differently, would show up here as two of
//! the three disagreeing about the SAME ARN.
//!
//! The rows span what the rule generalises over: how the target database came to be
//! (named through the registration's `Credentials`, named by its `DatabaseArn` — which
//! also spans the colon-segment branch of the modelled `Arn` pattern beside the
//! `.../path` branch), and the ways an ARN names no database of this Region (another
//! resource of a registration that exists, a database of a registration that does not, a
//! database id a registration never named, the right database spelled for another Region,
//! another service's resource altogether).
//!
//! Every call goes through `MultiServiceRouter::dispatch` (the harness
//! `tests/all/application_lifecycle.rs` owns), so the restJson1 routing, the boundary
//! constraint walk, the handler and the response serialization all run exactly as they do
//! in the emulator binary. Nothing reaches into `crate::state` directly: a target is only
//! made to exist by registering it through `RegisterApplication`, and a grant is only
//! believed when a later `GetResourcePermission` reports it back.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::application_lifecycle::{Emulator, Reply};
use crate::resource_permissions::{
    assert_invalid_database_arn, assert_policy_grants, get, invalid_database_arn_message, policy,
    put, registered_by_arn, COLON_SEGMENT_DATABASE_ARN, RESOURCE_ARN_MEMBER,
};
use crate::resource_tags::{application_arn, database_arn, register, registration};
use crate::validation_message_rendering::message;
use service_com_amazonaws_ssmsap_ssmsap::ops::types::PERMISSION_ACTION_TYPE_VALUES;

/// The Region this suite signs for, which is the Region every resource it registers
/// lives in.
const REGION: &str = "us-east-1";

/// A Region nothing here is registered in, so the same database spelled for it names no
/// database of the partition the calls run against.
const OTHER_REGION: &str = "us-west-2";

/// The source resource every row grants on its target: a source is the counterparty a
/// restore is permitted for, so it need not be a resource of this service at all.
const SOURCE: &str = "arn:aws:s3:::sap-backint-bucket/restores";

/// The application whose databases are named through its `Credentials`.
const CREDENTIALS_APPLICATION: &str = "target-rule-hdb";

/// The application that names its SAP HANA database by `DatabaseArn`.
const SUPPLIED_ARN_APPLICATION: &str = "target-rule-by-arn";

/// An application id nothing registers, so every ARN built from it names no resource of
/// this Region.
const UNREGISTERED_APPLICATION: &str = "target-rule-absent";

/// One row: how an assertion names it, the target ARN, and whether this Region holds a SAP
/// HANA database by that ARN — the one thing the rule decides.
struct Target {
    label: String,
    arn: String,
    is_database: bool,
}

/// The registrations the rows resolve against.
fn registrations() -> Vec<(&'static str, Value)> {
    vec![
        (
            CREDENTIALS_APPLICATION,
            registration(CREDENTIALS_APPLICATION, &[], Some(&["HDB", "SYSTEMDB"])),
        ),
        (
            SUPPLIED_ARN_APPLICATION,
            registered_by_arn(SUPPLIED_ARN_APPLICATION, COLON_SEGMENT_DATABASE_ARN),
        ),
    ]
}

/// The rows: the ARNs this Region holds a database by, and the ARNs it does not.
fn targets() -> Vec<Target> {
    let row = |label: &str, arn: String, is_database: bool| Target {
        label: label.to_string(),
        arn,
        is_database,
    };
    vec![
        // Served: the databases of the registrations, however they came to be.
        row(
            "the tenant database named through the registration's Credentials",
            database_arn(REGION, CREDENTIALS_APPLICATION, "HDB"),
            true,
        ),
        row(
            "the system database named through the registration's Credentials",
            database_arn(REGION, CREDENTIALS_APPLICATION, "SYSTEMDB"),
            true,
        ),
        row(
            "the database a registration named by DatabaseArn",
            COLON_SEGMENT_DATABASE_ARN.to_string(),
            true,
        ),
        // Refused: every other ARN, whether or not this Region holds the resource it
        // names.
        row(
            "the registration's own application ARN",
            application_arn(REGION, CREDENTIALS_APPLICATION),
            false,
        ),
        row(
            "a database ARN of an application nothing registered",
            database_arn(REGION, UNREGISTERED_APPLICATION, "HDB"),
            false,
        ),
        row(
            "a database id the registration never named",
            database_arn(REGION, CREDENTIALS_APPLICATION, "TNT9"),
            false,
        ),
        row(
            "the registration's own database spelled for another Region",
            database_arn(OTHER_REGION, CREDENTIALS_APPLICATION, "HDB"),
            false,
        ),
        row("another service's resource", SOURCE.to_string(), false),
    ]
}

/// `DeleteResourcePermission` for `resource` at [`REGION`]'s endpoint, carrying only the
/// `@required` member: the optional members narrow what a revocation removes and narrow
/// nothing about which ARNs it admits.
async fn revoke(emulator: &Emulator, resource: &str) -> Reply {
    emulator
        .send_in_region(
            REGION,
            "/delete-resource-permission",
            json!({ "ResourceArn": resource }),
        )
        .await
}

/// RULE: one place decides whether a `ResourceArn` names a SAP HANA database of this
/// account and Region and words the refusal, so the grant, the read and the revocation
/// serve the same ARNs and refuse the same ARNs with the same sentence — the input member
/// the grant's refusal attributes the value to being the only difference between them.
#[tokio::test]
async fn the_three_resource_permission_calls_admit_one_target() {
    let emulator = Emulator::new();
    // The rule is about WHICH resource the ARN names, so one of the model's permission
    // action types carries every row; the catalogue itself is pinned by
    // `tests/all/resource_permissions.rs`.
    let action = PERMISSION_ACTION_TYPE_VALUES[0];

    for (label, body) in registrations() {
        register(&emulator, label, body).await;
    }

    for target in targets() {
        let case = target.label.as_str();
        let arn = target.arn.as_str();

        let granted = put(&emulator, arn, action, SOURCE).await;
        let read = get(&emulator, arn, Some(action)).await;

        if target.is_database {
            let sources: BTreeSet<String> = BTreeSet::from([SOURCE.to_string()]);
            assert_policy_grants(&policy(&granted, case), arn, action, &sources, case);
            // The grant is observable by the read, which is what makes the ARN a target
            // rather than an accepted request.
            assert_policy_grants(&policy(&read, case), arn, action, &sources, case);

            let revoked = revoke(&emulator, arn).await;
            assert_eq!(
                revoked.status, 200,
                "case {case:?}: expected HTTP 200 from DeleteResourcePermission, got {revoked:?}"
            );
            let reread = get(&emulator, arn, None).await;
            assert_eq!(
                reread.status, 200,
                "case {case:?}: expected HTTP 200 from GetResourcePermission, got {reread:?}"
            );
            assert!(
                reread.member("Policy").is_none(),
                "case {case:?}: a target whose only grant was revoked carries no Policy, got \
                 {reread:?}"
            );
            continue;
        }

        let revoked = revoke(&emulator, arn).await;
        // All three refuse, with the status, code and sentence the one place words.
        assert_invalid_database_arn(&granted, Some(RESOURCE_ARN_MEMBER), arn, case);
        assert_invalid_database_arn(&read, None, arn, case);
        assert_invalid_database_arn(&revoked, None, arn, case);

        // ONE worded refusal, not three: the read's and the revocation's sentences are
        // the same bytes, and the grant's is that same sentence with the input member it
        // attributes the value to ahead of it.
        let stated = message(&read);
        assert_eq!(
            stated,
            invalid_database_arn_message(None, arn),
            "case {case:?}: expected {:?} from GetResourcePermission, got {stated:?}",
            invalid_database_arn_message(None, arn)
        );
        let revoked_message = message(&revoked);
        assert_eq!(
            revoked_message, stated,
            "case {case:?}: expected DeleteResourcePermission to state {stated:?}, got \
             {revoked_message:?}"
        );
        let granted_message = message(&granted);
        let attributed = format!("{RESOURCE_ARN_MEMBER}: {stated}");
        assert_eq!(
            granted_message, attributed,
            "case {case:?}: expected PutResourcePermission to state {attributed:?}, got \
             {granted_message:?}"
        );

        // The refusal persisted nothing, so the read is refused the same way again rather
        // than reporting a policy for an ARN that names no database.
        let reread = get(&emulator, arn, None).await;
        assert_invalid_database_arn(&reread, None, arn, case);
    }
}
