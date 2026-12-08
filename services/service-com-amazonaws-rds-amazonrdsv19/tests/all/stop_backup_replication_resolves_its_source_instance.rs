// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ORDER in which `StopDBInstanceAutomatedBackupsReplication`
//! resolves what its request names: the source DB instance its `SourceDBInstanceArn` points
//! at first, and the replication of that instance's automated backups into the Region the call
//! was made to second.
//!
//! The rule under test: a request that addresses a resource by ARN resolves that resource
//! before any guard over the state of a relationship it is part of. So an ARN that names no DB
//! instance in the Region it points at is refused the modelled `DBInstanceNotFoundFault`
//! (awsQuery code `DBInstanceNotFound`, HTTP 404), worded `Requested DB Instance <identifier>
//! not found in source region <region>` from the identifier the ARN carries and the Region it
//! points at — whatever the Region of the call holds — and only a source that DOES exist can
//! be refused `InvalidDBInstanceStateFault` (awsQuery code `InvalidDBInstanceState`, HTTP 400)
//! for a Region that holds no replication of it.
//!
//! The rows span how an ARN comes to resolve to no DB instance and how an existing one comes
//! to have no replication here: an instance that was never created, one created in another
//! Region than the ARN names, one that existed and was then deleted, one that exists and
//! replicates into another Region, and the Region of the call's own source addressed from a
//! third Region. The other side of the rule is asserted beside them: a refusal changes
//! nothing, and the replication this Region does hold is still served and still retains the
//! backups it had taken.
//!
//! Every call goes over the wire through `db_instances::emulator`, as a real awsQuery form
//! POST carrying the SigV4 credential scope the router keys on — each call signed for the
//! Region it belongs to, which is what makes a source Region and a destination Region two
//! Regions of one emulator — and the assertions read the XML the emulator answers with.
//!
//! Nothing here waits out a span: every state a transition this service owes leads to is
//! reached by polling a REPORTING call through `lifecycle_poll_loops::poll_until`.

use smithy_server_runtime::MultiServiceRouter;

use crate::db_instance_automated_backup_replication::{
    available_instance, describe_backups_of, start_replication, stop_replication, the_backup,
};
use crate::db_instances::{call_in, emulator, expect_error, expect_ok, optional_text, text};
use crate::lifecycle_poll_loops::poll_until;

/// The account id every generated emulator presents, which the ARN forms below are built with.
const ACCOUNT: &str = "000000000000";

/// The `awsQueryError` code of `InvalidDBInstanceStateFault`, as the model publishes it.
const INVALID_STATE: &str = "InvalidDBInstanceState";

/// The `awsQueryError` code of `DBInstanceNotFoundFault`, as the model publishes it.
const NOT_FOUND: &str = "DBInstanceNotFound";

/// The status a replicated automated backup reports once it has its first snapshot.
const ACTIVE: &str = "active";

/// The status it reports "after backup replication is stopped".
const RETAINED: &str = "retained";

/// `[(name, value.to_string()), ..]` — the query parameters of one call.
macro_rules! params {
    ($($name:expr => $value:expr),* $(,)?) => {
        [$(($name, $value.to_string())),*]
    };
}

/// A DB instance ARN of this service's own form, as `SourceDBInstanceArn` documents one
/// (`arn:aws:rds:us-west-2:123456789012:db:mydatabase`).
fn db_instance_arn(region: &str, identifier: &str) -> String {
    format!("arn:aws:rds:{region}:{ACCOUNT}:db:{identifier}")
}

/// The sentence a stop whose `SourceDBInstanceArn` names no DB instance is refused with: fixed
/// text around the identifier the ARN carries and the Region it points at.
fn not_found(identifier: &str, source_region: &str) -> String {
    format!("Requested DB Instance {identifier} not found in source region {source_region}")
}

/// The sentence a stop whose source exists and names no replication into the Region of the
/// call is refused with: fixed text around the one variable part, the ARN the request carried.
fn not_replicating(source_arn: &str) -> String {
    format!("DB Instance {source_arn} is not replicating to the current region.")
}

/// Start a replication of `source_arn`'s backups into `destination` and poll them to `active`,
/// so the stop under test acts on a replication fully in force.
async fn replication_in_force(
    router: &MultiServiceRouter,
    case: &str,
    destination: &str,
    source_arn: &str,
    resource_id: &str,
) {
    expect_ok(
        case,
        start_replication(router, destination, source_arn, &[]).await,
    );
    poll_until(
        case,
        "the replicated backups reaching active",
        || describe_backups_of(router, destination, resource_id),
        |status, body| status == 200 && optional_text(body, "Status").as_deref() == Some(ACTIVE),
    )
    .await;
}

/// `DeleteDBInstance` in `region`, polled until that Region reports the instance no more — the
/// removal being a transition the clock owes rather than one the call completes.
async fn delete_instance(router: &MultiServiceRouter, case: &str, region: &str, identifier: &str) {
    expect_ok(
        case,
        call_in(
            router,
            region,
            "DeleteDBInstance",
            &params![
                "DBInstanceIdentifier" => identifier,
                "SkipFinalSnapshot" => true,
                "DeleteAutomatedBackups" => true,
            ],
        )
        .await,
    );
    let describe = params!["DBInstanceIdentifier" => identifier];
    poll_until(
        case,
        &format!("{identifier} being gone from {region}"),
        || call_in(router, region, "DescribeDBInstances", &describe),
        |status, _| status == 404,
    )
    .await;
}

/// What a row expects of the refusal: the HTTP status, the awsQuery code and the message.
struct Refusal {
    status: u16,
    code: &'static str,
    message: String,
}

#[tokio::test]
async fn a_stop_resolves_its_source_instance_before_this_regions_replication() {
    let router = emulator();
    let destination = "eu-west-1";

    // What this Region DOES hold: one replication in force, from an instance in another Region.
    let case = "the replication this Region holds";
    let (held_id, held) = available_instance(
        &router,
        case,
        "us-west-2",
        "emu-stop-resolves-held",
        "mysql",
        2,
    )
    .await;
    replication_in_force(&router, case, destination, &held, &held_id).await;

    // An instance that exists and replicates into ANOTHER Region than the call.
    let case = "an instance replicating into another Region";
    let (elsewhere_id, elsewhere) = available_instance(
        &router,
        case,
        "us-west-2",
        "emu-stop-resolves-elsewhere",
        "mariadb",
        1,
    )
    .await;
    replication_in_force(&router, case, "sa-east-1", &elsewhere, &elsewhere_id).await;

    // An instance whose replication into this Region is in force and whose source is then
    // DELETED: the ARN resolved when the replication started and resolves to nothing now.
    let case = "a source deleted after its replication started";
    let (gone_id, gone) = available_instance(
        &router,
        case,
        "us-west-2",
        "emu-stop-resolves-gone",
        "postgres",
        1,
    )
    .await;
    replication_in_force(&router, case, destination, &gone, &gone_id).await;
    delete_instance(&router, case, "us-west-2", "emu-stop-resolves-gone").await;

    // The rows differ in WHY the request names no replication to stop here: the first three
    // resolve to no DB instance at all, the last two to one that exists and replicates
    // elsewhere or nowhere.
    let rows: Vec<(&str, &str, String, Refusal)> = vec![
        (
            "an instance that was never created",
            destination,
            db_instance_arn("us-west-2", "emu-stop-resolves-ghost"),
            Refusal {
                status: 404,
                code: NOT_FOUND,
                message: not_found("emu-stop-resolves-ghost", "us-west-2"),
            },
        ),
        (
            "an instance that was never created, in the Region of the call",
            destination,
            db_instance_arn(destination, "emu-stop-resolves-ghost-local"),
            Refusal {
                status: 404,
                code: NOT_FOUND,
                message: not_found("emu-stop-resolves-ghost-local", destination),
            },
        ),
        (
            "a source deleted after its replication started",
            destination,
            gone.clone(),
            Refusal {
                status: 404,
                code: NOT_FOUND,
                message: not_found("emu-stop-resolves-gone", "us-west-2"),
            },
        ),
        (
            "an instance that exists and replicates into another Region",
            destination,
            elsewhere.clone(),
            Refusal {
                status: 400,
                code: INVALID_STATE,
                message: not_replicating(&elsewhere),
            },
        ),
        (
            "the held source, addressed from a Region holding no replication of it",
            "ap-northeast-1",
            held.clone(),
            Refusal {
                status: 400,
                code: INVALID_STATE,
                message: not_replicating(&held),
            },
        ),
    ];
    for (case, request_region, source_arn, expected) in &rows {
        let refused = expect_error(
            case,
            stop_replication(&router, request_region, source_arn).await,
            expected.status,
            expected.code,
        );
        assert_eq!(
            text(&refused, "Message"),
            expected.message,
            "case {case:?}: expected {:?}, got {refused}",
            expected.message
        );
    }

    // The replications those refusals walked past are untouched: each is still reported by the
    // Region that holds it, and the one whose source still exists is stopped there and retains
    // the backups it had taken.
    let case = "the replication whose source is gone, after the refusal";
    let reported = expect_ok(
        case,
        describe_backups_of(&router, destination, &gone_id).await,
    );
    assert_eq!(
        text(&the_backup(case, &reported), "Status"),
        ACTIVE,
        "case {case:?}: a refusal changes nothing a later caller sees, got {reported}"
    );

    for (case, region, source_arn, resource_id) in [
        (
            "the replication this Region holds, after the refusals",
            destination,
            &held,
            &held_id,
        ),
        (
            "the replication another Region holds, after the refusals",
            "sa-east-1",
            &elsewhere,
            &elsewhere_id,
        ),
    ] {
        let stopped = expect_ok(case, stop_replication(&router, region, source_arn).await);
        assert_eq!(
            text(&the_backup(case, &stopped), "Status"),
            RETAINED,
            "case {case:?}: the Region holding the replication stops it, got {stopped}"
        );
        let reported = expect_ok(
            case,
            describe_backups_of(&router, region, resource_id).await,
        );
        assert_eq!(
            text(&the_backup(case, &reported), "Status"),
            RETAINED,
            "case {case:?}: that Region keeps reporting the retained backups, got {reported}"
        );
    }
}
