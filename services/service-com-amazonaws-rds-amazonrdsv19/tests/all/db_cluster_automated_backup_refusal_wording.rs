// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH of the two sentences `DeleteDBClusterAutomatedBackup` answers its
//! one not-found fault with, over the ways a Region stops holding a cluster's automated backups.
//! The spelling of each sentence is read from the sibling suite that owns it
//! (`crate::cluster_automated_backup_not_found_sentence`), so there is one reading of both.
//!
//! Every call goes over the wire through `db_instances::emulator`, the one mounting helper
//! this test target has, as a real awsQuery form POST carrying the SigV4 credential scope the
//! router keys on, and every assertion reads the XML the emulator answered with.
//!
//! The rule under test: where one not-found fault covers both a resource the Region HELD and
//! removed and an identifier it never held one under, the two conditions carry the same HTTP
//! status and the same error code and are told apart by their MESSAGE alone — so the service
//! remembers the identifiers whose automated backups it stopped holding and words a call that
//! names one of them as backups that are GONE, and only an identifier it never held any under
//! as one it does not know.
//!
//! The rows span what the rule generalises over: WHAT stopped the Region holding the backups
//! (the reclamation of a retained backup, a cluster delete that took the documented default,
//! a cluster delete that asked for the removal), the engine and retention of the source
//! cluster, which of the two spellings the refused call names the backups by (the source
//! cluster's `DbClusterResourceId` or the backup's own ARN), the case the id is written in,
//! and — for the other sentence — the FORM of an identifier the Region never held backups
//! under.
//!
//! Nothing here waits on the clock: every transition this service owes is waited for by
//! polling a REPORTING call through the one poll loop this test target has
//! (`crate::lifecycle_poll_loops::poll_until`), so what ends a wait is the CONDITION.

use smithy_server_runtime::MultiServiceRouter;

use crate::cluster_automated_backup_not_found_sentence::{
    backup_arn, removed_sentence, unknown_sentence, NOT_FOUND,
};
use crate::db_instances::{call, emulator, expect_error, expect_ok, optional_text, text, REGION};
use crate::lifecycle_poll_loops::poll_until;

/// What the cluster delete asked about the automated backups of the cluster it retired.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Asked {
    /// `DeleteAutomatedBackups=false`: keep them, so the reclamation is what removes them.
    Keep,
    /// The member absent, which is the documented default: the delete removes them.
    Default,
    /// `DeleteAutomatedBackups=true`: the delete removes them.
    Remove,
}

impl Asked {
    /// The member as the delete sends it, if at all.
    fn member(self) -> Option<&'static str> {
        match self {
            Self::Keep => Some("false"),
            Self::Default => None,
            Self::Remove => Some("true"),
        }
    }
}

/// One row: a cluster whose automated backups this Region holds and then stops holding, and
/// how the call that is refused afterwards names them.
struct Row {
    case: &'static str,
    identifier: &'static str,
    engine: &'static str,
    /// `BackupRetentionPeriod` the cluster is created with; a cluster that keeps backups has
    /// a floor of one day ("Retention period must be between 1 and 35").
    retention: i32,
    asked: Asked,
    /// Whether the refused call names the backups by the backup's own ARN rather than by the
    /// source cluster's `DbClusterResourceId`. The operation documents both spellings.
    by_arn: bool,
    /// Whether the refused call writes the resource id in the opposite case ("This parameter
    /// isn't case-sensitive").
    flip_case: bool,
}

/// The rows differ along what the rule generalises over: what stopped the Region holding the
/// backups, the engine and retention of the source cluster, the spelling the refused call
/// names them by, and the case that spelling is written in.
const ROWS: &[Row] = &[
    Row {
        case: "backups reclaimed after the delete kept them",
        identifier: "emu-cabw-keep",
        engine: "aurora-mysql",
        retention: 1,
        asked: Asked::Keep,
        by_arn: false,
        flip_case: false,
    },
    Row {
        case: "backups reclaimed by their ARN after the delete kept them",
        identifier: "emu-cabw-keep-arn",
        engine: "aurora-postgresql",
        retention: 35,
        asked: Asked::Keep,
        by_arn: true,
        flip_case: false,
    },
    Row {
        case: "backups the cluster delete removed by default",
        identifier: "emu-cabw-default",
        engine: "aurora-mysql",
        retention: 7,
        asked: Asked::Default,
        by_arn: false,
        flip_case: false,
    },
    Row {
        case: "backups the cluster delete was asked to remove, named in the other case",
        identifier: "emu-cabw-remove",
        engine: "aurora-postgresql",
        retention: 14,
        asked: Asked::Remove,
        by_arn: false,
        flip_case: true,
    },
];

/// `DescribeDBClusters` for one cluster, as the HTTP status and the body.
async fn read_cluster(router: &MultiServiceRouter, identifier: &str) -> (u16, String) {
    call(
        router,
        "DescribeDBClusters",
        &[("DBClusterIdentifier", identifier)],
    )
    .await
}

/// `DescribeDBClusterAutomatedBackups` for one source cluster's resource id, as the HTTP
/// status and the body.
async fn read_backup(router: &MultiServiceRouter, resource_id: &str) -> (u16, String) {
    call(
        router,
        "DescribeDBClusterAutomatedBackups",
        &[("DbClusterResourceId", resource_id)],
    )
    .await
}

/// `DeleteDBClusterAutomatedBackup` for one value of the member, as the HTTP status and body.
async fn reclaim(router: &MultiServiceRouter, named: &str) -> (u16, String) {
    call(
        router,
        "DeleteDBClusterAutomatedBackup",
        &[("DbClusterResourceId", named)],
    )
    .await
}

/// Create a cluster that keeps automated backups, poll it to `available`, then delete it as
/// `asked` and poll until it has left the store. Answers its `DbClusterResourceId`.
async fn retired_cluster(
    router: &MultiServiceRouter,
    case: &str,
    identifier: &str,
    engine: &str,
    retention: i32,
    asked: Asked,
) -> String {
    let retention = retention.to_string();
    expect_ok(
        case,
        call(
            router,
            "CreateDBCluster",
            &[
                ("DBClusterIdentifier", identifier),
                ("Engine", engine),
                ("MasterUsername", "emuadmin"),
                ("MasterUserPassword", "emu-Secret-99"),
                ("BackupRetentionPeriod", retention.as_str()),
            ],
        )
        .await,
    );
    let (body, _) = poll_until(
        case,
        &format!("{identifier} reaching available"),
        || read_cluster(router, identifier),
        |status, body| {
            status == 200 && optional_text(body, "Status").as_deref() == Some("available")
        },
    )
    .await;
    let resource_id = text(&body, "DbClusterResourceId");

    let mut delete = vec![
        ("DBClusterIdentifier", identifier),
        ("SkipFinalSnapshot", "true"),
    ];
    if let Some(member) = asked.member() {
        delete.push(("DeleteAutomatedBackups", member));
    }
    expect_ok(case, call(router, "DeleteDBCluster", &delete).await);
    // The cluster's removal is the transition the accepted delete OWES, so what follows is
    // read once the cluster itself has left the store — waited for by polling the report.
    poll_until(
        case,
        &format!("{identifier} leaving the store"),
        || read_cluster(router, identifier),
        |status, _| status == 404,
    )
    .await;
    resource_id
}

/// Write `resource_id` in the opposite case, which is the same id ("This parameter isn't
/// case-sensitive").
fn flipped(resource_id: &str) -> String {
    resource_id
        .chars()
        .map(|character| match character.is_ascii_uppercase() {
            true => character.to_ascii_lowercase(),
            false => character.to_ascii_uppercase(),
        })
        .collect()
}

#[tokio::test]
async fn backups_this_region_held_and_removed_are_refused_as_backups_that_are_gone() {
    let router = emulator();

    for row in ROWS {
        let resource_id = retired_cluster(
            &router,
            row.case,
            row.identifier,
            row.engine,
            row.retention,
            row.asked,
        )
        .await;

        if row.asked == Asked::Keep {
            // The delete kept the backups, so the RECLAMATION is what stops this Region
            // holding them: it is waited for through the report and then succeeds.
            poll_until(
                row.case,
                &format!("the retained backup of {}", row.identifier),
                || read_backup(&router, &resource_id),
                |status, _| status == 200,
            )
            .await;
            expect_ok(row.case, reclaim(&router, &resource_id).await);
        }

        // However this Region stopped holding them, the backups of this id WERE here, so the
        // refusal is the sentence for backups that are gone — over the value the request
        // carried, in whichever spelling and case this row names them by.
        let spelled = match row.by_arn {
            true => backup_arn(REGION, &resource_id),
            false => resource_id.clone(),
        };
        let named = match row.flip_case {
            true => flipped(&spelled),
            false => spelled,
        };
        let refused = expect_error(row.case, reclaim(&router, &named).await, 404, NOT_FOUND);
        assert_eq!(
            text(&refused, "Message"),
            removed_sentence(&named),
            "case {:?}: expected the sentence for backups this Region held and removed, got \
             {refused}",
            row.case
        );
        // And it is NOT the sentence reserved for an id this Region never held backups under:
        // the two conditions share the status and the code, so the message is the whole of
        // what tells them apart.
        assert_ne!(
            text(&refused, "Message"),
            unknown_sentence(&named),
            "case {:?}: the two conditions must not share one sentence, got {refused}",
            row.case
        );
    }
}

/// The identifiers this Region never held automated backups under, in the forms a caller
/// sends them in: a well-formed resource id of the width this service mints
/// (`DbClusterResourceId` is "unique to an Amazon Web Services Region"), the same form in
/// lower case, a backup ARN naming such an id, and a value of no particular form at all.
fn never_held_values() -> Vec<(&'static str, String)> {
    vec![
        (
            "a well-formed resource id nothing minted",
            "cluster-NOTHINGHEREATALL00000000".to_string(),
        ),
        (
            "the same form in lower case",
            "cluster-nothinghereatall00000001".to_string(),
        ),
        (
            "a backup ARN naming an id nothing minted",
            backup_arn(REGION, "cluster-NEVERMINTEDATALL00000002"),
        ),
        (
            "a value of no resource-id form",
            "not-a-resource-id".to_string(),
        ),
    ]
}

#[tokio::test]
async fn an_id_this_region_never_held_backups_under_is_refused_the_other_sentence() {
    let router = emulator();

    // This Region HAS stopped holding one cluster's backups, so what follows cannot pass by
    // the Region remembering nothing: the record exists, and it is about another id.
    let retired = retired_cluster(
        &router,
        "a retired cluster of the same Region",
        "emu-cabw-other",
        "aurora-mysql",
        7,
        Asked::Default,
    )
    .await;
    let refused = expect_error(
        "a retired cluster of the same Region",
        reclaim(&router, &retired).await,
        404,
        NOT_FOUND,
    );
    assert_eq!(
        text(&refused, "Message"),
        removed_sentence(&retired),
        "case {:?}: expected the sentence for backups this Region held and removed, got \
         {refused}",
        "a retired cluster of the same Region"
    );

    for (case, named) in never_held_values() {
        let refused = expect_error(case, reclaim(&router, &named).await, 404, NOT_FOUND);
        assert_eq!(
            text(&refused, "Message"),
            unknown_sentence(&named),
            "case {case:?}: expected the sentence for an id this Region never held backups \
             under, got {refused}"
        );
    }
}
