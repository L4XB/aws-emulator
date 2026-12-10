// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the SENTENCE `DeleteDBClusterAutomatedBackup` refuses with when the
//! `DbClusterResourceId` it was given names no cluster automated backup in the signed Region.
//!
//! Every call goes over the wire through `db_instances::emulator`, the one mounting helper
//! this test target has, as a real awsQuery form POST carrying the SigV4 credential scope the
//! router keys on, and every assertion reads the XML the emulator answered with.
//!
//! The rule under test: the `DBClusterAutomatedBackupNotFoundFault` this operation answers is a
//! FIXED sentence around ONE variable part — the `DbClusterResourceId` the request carried,
//! reproduced as the request wrote it — whatever form that value takes, while the refusal stays
//! HTTP 404 under the fault code the model binds (smithy_query operation
//! DeleteDBClusterAutomatedBackup: `DbClusterResourceId` String required, with no length or
//! pattern constraint on it; `DBClusterAutomatedBackupNotFoundFault` httpError 404 /
//! awsQueryError DBClusterAutomatedBackupNotFoundFault). The model carries no message template
//! for the fault, so the sentence itself is recorded behavior; the status and the code are
//! modeled. WHICH fixed text it is follows from the CONDITION, since the status and the code
//! are the same for both: an id this Region never held cluster automated backups under reads
//! [`unknown_sentence`], and one whose backups it held and holds no more reads
//! [`removed_sentence`] — the discrimination the sibling suite
//! `crate::db_cluster_automated_backup_refusal_wording` spans.
//!
//! The rows span what the rule generalises over: the FORM of the value (the published
//! `cluster-`-prefixed resource id, a lowercase one, one with another prefix, the automated
//! backup's own ARN spelling — of this Region and of another — a one-character value and one
//! far longer than any id AWS allocates), and the REASON it resolves to nothing (nothing was
//! ever allocated under it, the backup belongs to another Region, the backup was already
//! reclaimed by an earlier call).
//!
//! Nothing here waits on the clock: every transition this service owes is waited for by
//! polling a REPORTING call through the one poll loop this test target has
//! (`crate::lifecycle_poll_loops::poll_until`), so what ends a wait is the CONDITION.

use std::collections::BTreeSet;

use crate::db_instances::{
    call, call_in, emulator, expect_error, expect_ok, optional_text, text, REGION,
};
use crate::lifecycle_poll_loops::poll_until;

/// The wire error `<Code>` the model binds `DBClusterAutomatedBackupNotFoundFault` to.
///
/// `pub(crate)` so the sibling suite that reaches the same fault from the BOUNDARY side
/// (`crate::db_cluster_automated_backup_boundary`) names it through this one definition.
pub(crate) const NOT_FOUND: &str = "DBClusterAutomatedBackupNotFoundFault";

/// The account id every generated emulator presents, which the ARNs below are built against.
const ACCOUNT: &str = "000000000000";

/// The FIXED text of the sentence for a `DbClusterResourceId` this Region has never held
/// cluster automated backups under: everything before the one value it names.
const UNKNOWN_FIXED_TEXT: &str =
    "The DB cluster automated backups weren't found for the following DB cluster resource id: ";

/// The FIXED text of the sentence for a `DbClusterResourceId` whose cluster automated backups
/// this Region HELD and holds no more — the backups the caller asked about are gone.
const REMOVED_FIXED_TEXT: &str = "The DB cluster automated backups weren't found for: ";

/// The sentence Amazon RDS answers this call's not-found fault with for an id this Region never
/// held cluster automated backups under, around the one value the request carried: fixed text,
/// then that value, then the terminating period.
///
/// `pub(crate)` for the reason [`NOT_FOUND`] is: one reading of the sentence for every suite of
/// this test target that asserts it.
pub(crate) fn unknown_sentence(named: &str) -> String {
    format!("{UNKNOWN_FIXED_TEXT}{named}.")
}

/// The sentence it answers for an id whose cluster automated backups this Region HELD and holds
/// no more: the other fixed text around the same variable part, and no terminating period.
///
/// `pub(crate)` for the reason [`unknown_sentence`] is.
pub(crate) fn removed_sentence(named: &str) -> String {
    format!("{REMOVED_FIXED_TEXT}{named}")
}

/// `arn:aws:rds:<region>:<account>:cluster-auto-backup:<DbClusterResourceId>` — an ARN of the
/// resource type `DBClusterAutomatedBackupsArn` carries, built around the SOURCE CLUSTER's
/// resource id.
///
/// It is not the form the member PUBLISHES: a published ARN carries the backup's own `ab-` id
/// (`snapshot_and_backup_envelope_members` pins that shape). This is the legacy spelling the
/// operations still ACCEPT as input — `cluster_resource_id_named_by` reads the resource id
/// straight out of it — which is what makes it the second spelling the rows below name a
/// backup by ("the DbClusterResourceId value of the source DB cluster or the Amazon Resource
/// Name (ARN) of the automated backups").
///
/// `pub(crate)` for the reason [`NOT_FOUND`] is: one reading of that form for every suite of
/// this test target that builds one.
pub(crate) fn backup_arn(region: &str, resource_id: &str) -> String {
    format!("arn:aws:rds:{region}:{ACCOUNT}:cluster-auto-backup:{resource_id}")
}

/// The values one `DeleteDBClusterAutomatedBackup` request can carry that this Region has never
/// held a cluster automated backup under, differing along the FORM of the value.
fn unresolvable_values() -> Vec<(&'static str, String)> {
    vec![
        (
            "the published resource-id form, never allocated here",
            "cluster-NOTHINGALLOCATEDUNDERTHIS".to_string(),
        ),
        (
            "a lowercase hexadecimal resource id",
            "cluster-0a1b2c3d4e5f60718293a4b5".to_string(),
        ),
        (
            "a value carrying another resource prefix",
            "db-ABCDEF0123456789ABCDEF0123".to_string(),
        ),
        (
            "the backup's own ARN spelling, with nothing behind it",
            backup_arn(REGION, "cluster-NOTHINGBEHINDTHISARN0000"),
        ),
        (
            "the backup's ARN spelling naming another Region",
            backup_arn("eu-central-1", "cluster-NOTHINGBEHINDTHISARN0000"),
        ),
        ("a one-character value", "x".to_string()),
        (
            "a value far longer than any resource id AWS allocates",
            format!("cluster-{}", "Z".repeat(200)),
        ),
        (
            "a value carrying the characters XML escapes",
            METACHARACTER_VALUE.to_string(),
        ),
    ]
}

/// A requested value carrying all five characters XML gives an entity to. The member has no
/// pattern constraint, so a caller CAN send one, and the sentence that names it back travels
/// inside the fault envelope: it must be escaped on the wire and decode back to what was sent.
const METACHARACTER_VALUE: &str = "cluster-<&\"'>-NOTHINGHERE";

#[tokio::test]
async fn the_not_found_refusal_names_the_resource_id_the_request_carried() {
    let router = emulator();
    // What is left of each row's own sentence once that row's value and the terminating period
    // are taken off it. Read out of the RESPONSES and only then compared, so the sentence is
    // judged as a template: one fixed text for every row, whatever the row sent.
    let mut fixed_texts: BTreeSet<String> = BTreeSet::new();
    for (case, sent) in unresolvable_values() {
        let refused = expect_error(
            case,
            call(
                &router,
                "DeleteDBClusterAutomatedBackup",
                &[("DbClusterResourceId", sent.as_str())],
            )
            .await,
            404,
            NOT_FOUND,
        );
        let message = text(&refused, "Message");
        let fixed = message.strip_suffix(&format!("{sent}.")).unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a message ending in the value it could not resolve \
                 and a period, got {message:?}"
            )
        });
        fixed_texts.insert(fixed.to_string());
    }

    // ONE fixed text for every row — a sentence worded per value, or one that names no value at
    // all, leaves more than one here — and that text is the one Amazon RDS words this fault with
    // for an id it never held backups under.
    assert_eq!(
        fixed_texts.len(),
        1,
        "expected ONE fixed text around every row's own value, got {fixed_texts:?}"
    );
    assert_eq!(
        fixed_texts.first().map(String::as_str),
        Some(UNKNOWN_FIXED_TEXT),
        "expected the sentence Amazon RDS words this fault with, got {fixed_texts:?}"
    );
}

#[tokio::test]
async fn the_refused_value_reaches_the_wire_escaped_and_decodes_back_to_the_sentence() {
    const CASE: &str = "a requested value carrying the characters XML escapes";

    let router = emulator();
    let refused = expect_error(
        CASE,
        call(
            &router,
            "DeleteDBClusterAutomatedBackup",
            &[("DbClusterResourceId", METACHARACTER_VALUE)],
        )
        .await,
        404,
        NOT_FOUND,
    );

    // The RAW bytes of the `<Message>` element: the value is request data, so none of it may
    // reach the wire as markup of its own.
    let open = "<Message>";
    let start = refused
        .find(open)
        .map(|at| at + open.len())
        .unwrap_or_else(|| panic!("case {CASE:?}: the fault carries a Message: {refused}"));
    let end = refused[start..]
        .find("</Message>")
        .map(|at| start + at)
        .unwrap_or_else(|| panic!("case {CASE:?}: the fault closes its Message: {refused}"));
    let raw = &refused[start..end];
    assert!(
        !raw.contains('<') && !raw.contains('>'),
        "case {CASE:?}: expected no raw angle bracket inside the Message, got {raw:?}"
    );
    // The five entities the XML specification predefines, plus the numeric form.
    const REFERENCES: &[&str] = &["&amp;", "&lt;", "&gt;", "&quot;", "&apos;", "&#"];
    for (at, _) in raw.match_indices('&') {
        let tail = &raw[at..];
        assert!(
            REFERENCES.iter().any(|entity| tail.starts_with(entity)),
            "case {CASE:?}: expected every & inside the Message to open a character \
             reference, got {tail:?} in {raw:?}"
        );
    }

    // And decoded, it is the same template around exactly what the request sent.
    let message = text(&refused, "Message");
    assert_eq!(
        message,
        unknown_sentence(METACHARACTER_VALUE),
        "case {CASE:?}: expected the sentence naming the value as sent, got {message:?}"
    );
}

#[tokio::test]
async fn a_backup_of_another_region_and_one_already_reclaimed_read_their_own_sentence() {
    const CASE: &str = "a retained cluster automated backup reclaimed once";
    const IDENTIFIER: &str = "emu-cabns-source";
    // Another Region of the published AWS region-id form, whose store holds no backup at
    // all: RDS is regional, so the id below names nothing there.
    const ELSEWHERE: &str = "eu-west-1";

    let router = emulator();
    expect_ok(
        CASE,
        call(
            &router,
            "CreateDBCluster",
            &[
                ("DBClusterIdentifier", IDENTIFIER),
                ("Engine", "aurora-postgresql"),
                ("MasterUsername", "emuadmin"),
                ("MasterUserPassword", "emu-Secret-99"),
                ("BackupRetentionPeriod", "7"),
            ],
        )
        .await,
    );
    let (reported, _) = poll_until(
        CASE,
        "the source cluster reaching available",
        || {
            call(
                &router,
                "DescribeDBClusters",
                &[("DBClusterIdentifier", IDENTIFIER)],
            )
        },
        |status, body| {
            status == 200 && optional_text(body, "Status").as_deref() == Some("available")
        },
    )
    .await;
    let resource_id = text(&reported, "DbClusterResourceId");

    expect_ok(
        CASE,
        call(
            &router,
            "DeleteDBCluster",
            &[
                ("DBClusterIdentifier", IDENTIFIER),
                ("SkipFinalSnapshot", "true"),
                ("DeleteAutomatedBackups", "false"),
            ],
        )
        .await,
    );
    // The cluster's removal is the transition the accepted delete OWES, and the retained
    // backup is what it leaves behind: both are waited for by polling a report, never by
    // sleeping.
    poll_until(
        CASE,
        "the source cluster leaving the store",
        || {
            call(
                &router,
                "DescribeDBClusters",
                &[("DBClusterIdentifier", IDENTIFIER)],
            )
        },
        |status, _| status == 404,
    )
    .await;
    let by_resource_id = [("DbClusterResourceId", resource_id.clone())];
    poll_until(
        CASE,
        "the retained backup of the source cluster",
        || {
            call(
                &router,
                "DescribeDBClusterAutomatedBackups",
                &by_resource_id,
            )
        },
        |status, _| status == 200,
    )
    .await;

    // A backup that IS here, but in another Region, is no backup of the Region the request was
    // signed for — and the refusal of that request names the id it carried, not the Region's.
    let refused = expect_error(
        CASE,
        call_in(
            &router,
            ELSEWHERE,
            "DeleteDBClusterAutomatedBackup",
            &[("DbClusterResourceId", resource_id.as_str())],
        )
        .await,
        404,
        NOT_FOUND,
    );
    assert_eq!(
        text(&refused, "Message"),
        unknown_sentence(&resource_id),
        "case {CASE:?}: a refusal in another Region names the id it was given: {refused}"
    );
    // That refusal took nothing: the backup is still reported where it lives.
    let still_there = expect_ok(
        CASE,
        call(
            &router,
            "DescribeDBClusterAutomatedBackups",
            &[("DbClusterResourceId", resource_id.as_str())],
        )
        .await,
    );
    assert_eq!(
        text(&still_there, "Status"),
        "retained",
        "case {CASE:?}: the refused delete removed nothing: {still_there}"
    );

    // Reclaimed in its own Region, the backup is answered back once...
    let removed = expect_ok(
        CASE,
        call(
            &router,
            "DeleteDBClusterAutomatedBackup",
            &[("DbClusterResourceId", resource_id.as_str())],
        )
        .await,
    );
    assert_eq!(
        text(&removed, "DbClusterResourceId"),
        resource_id,
        "case {CASE:?}: the delete answers the backup it removed: {removed}"
    );
    // ...and every later delete, in whichever of the two spellings it names the gone backup
    // by, reads the sentence for backups this Region HELD and holds no more, around the value
    // THAT request sent — never the sentence for an id it never held any under.
    for named in [
        resource_id.clone(),
        backup_arn(REGION, &resource_id),
        backup_arn("eu-central-1", &resource_id),
    ] {
        let refused = expect_error(
            CASE,
            call(
                &router,
                "DeleteDBClusterAutomatedBackup",
                &[("DbClusterResourceId", named.as_str())],
            )
            .await,
            404,
            NOT_FOUND,
        );
        assert_eq!(
            text(&refused, "Message"),
            removed_sentence(&named),
            "case {CASE:?}: the repeat delete of {named:?} names what it sent, as backups that \
             are gone: {refused}"
        );
    }
}
