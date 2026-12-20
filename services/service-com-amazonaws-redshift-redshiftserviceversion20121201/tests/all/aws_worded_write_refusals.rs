// SPDX-License-Identifier: CC0-1.0

//! The CLASS and the SENTENCE three write refusals of this service answer with,
//! end to end over the awsQuery wire.
//!
//! Every case drives a real HTTP request through the same `MultiServiceRouter`
//! the production router builds (the harness is shared with
//! [`crate::cluster_lifecycle`]), so each assertion covers the whole walk:
//! form-urlencoded deserialize -> handler -> XML serialize.
//!
//! The RULES asserted here, each over a table spanning what it generalises over
//! rather than over one spelling:
//!
//! 1. A request that names a snapshot schedule this account holds none under is
//!    refused `SnapshotScheduleNotFound` by every operation that DEREFERENCES a
//!    schedule, with the identifier the request spelled as the only variable part
//!    of the sentence — worded `Schedule '<ScheduleIdentifier>' not found` by the
//!    cluster write that associates one, and `No snapshot schedule found for
//!    schedule identifier <ScheduleIdentifier>` by the change to a schedule's own
//!    definitions. A release from a cluster that is on no schedule finds no
//!    schedule either, so it carries the same fault.
//! 2. `ModifyCluster` settles WHETHER ANYTHING WOULD CHANGE before it weighs any
//!    member's value: a request that asks for no modification at all — including
//!    a `ClusterType` with neither a `NodeType` nor a `NumberOfNodes` beside it,
//!    which on its own cannot resize anything ("when resizing a cluster, you must
//!    specify both the number of nodes and the node type") — is refused 400
//!    `InvalidParameterCombination` `No modifications were requested`, and only a
//!    request that asks for something reaches the per-member checks. There, a
//!    `ClusterType` the service does not publish is one member's VALUE, while a
//!    type and a count that cannot describe one cluster are parameters that
//!    cannot hold TOGETHER — and this operation words those sentences with no
//!    closing period.
//! 3. A create under a name the account already holds a cluster parameter group
//!    under is refused `Parameter group <name> already exists`, where the name is
//!    the one the colliding group is STORED under — the folded, lower-case form —
//!    whatever case the losing request spelled, because a group name is stored
//!    and matched case-insensitively.
//!
//! The sentences are spelled out in this suite rather than read off the crate
//! under test, so no row can pass by restating whatever the handler happened to
//! build. (The sentence the event-subscription writes refuse an unresolvable
//! Amazon SNS topic with is asserted in [`crate::event_subscriptions`], which
//! owns the harness that mounts Amazon SNS.)

use service_com_amazonaws_redshift_redshiftserviceversion20121201::state;

use crate::cluster_lifecycle::{Answer, Emulator};

/// The parameters one row sends beside the resource it names.
type Params = Vec<(String, String)>;

/// POST one action with owned parameters, so a row can build its values.
async fn call(emulator: &Emulator, action: &str, params: &Params) -> Answer {
    let borrowed: Vec<(&str, &str)> = params
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    emulator.call(action, &borrowed).await
}

/// One form parameter, owned so a row can build it from a borrowed value.
fn pair(name: &str, value: &str) -> (String, String) {
    (name.to_string(), value.to_string())
}

/// Assert the status and the awsQuery error code of one refusal.
fn assert_refused(case: &str, answer: &Answer, status: u16, code: &str) {
    assert_eq!(
        (answer.status, answer.error_code()),
        (status, Some(code.to_string())),
        "case {case}: expected {status} {code}, got {} / {:?} with body {}",
        answer.status,
        answer.error_code(),
        answer.body
    );
}

/// Assert the `Message` of one answer, verbatim.
fn assert_message(case: &str, answer: &Answer, expected: &str) {
    assert_eq!(
        answer.text("Message").as_deref(),
        Some(expected),
        "case {case}: expected the message {expected:?}, got {:?} with body {}",
        answer.text("Message"),
        answer.body
    );
}

/// Create a cluster and wait until it is serving, so a configuration change
/// reaches it rather than being refused for work already in flight.
async fn serving_cluster(emulator: &Emulator, case: &str, identifier: &str) {
    let created = emulator.create_minimal(identifier).await;
    assert_eq!(
        created.status, 200,
        "case {case}: CreateCluster {identifier} expected 200, got {} with body {}",
        created.status, created.body
    );
    emulator
        .poll_until(
            case,
            "DescribeClusters",
            &[("ClusterIdentifier", identifier)],
            |answer| answer.text("ClusterStatus").as_deref() == Some(state::STATUS_AVAILABLE),
        )
        .await;
}

// ------------------------------------------------- 1. the unknown schedule

/// The sentence the CLUSTER write that associates a cluster with a snapshot
/// schedule refuses an identifier this account holds nothing under with.
fn schedule_not_found_sentence(identifier: &str) -> String {
    format!("Schedule '{identifier}' not found")
}

/// The sentence the change to a SCHEDULE'S OWN definitions
/// (`ModifySnapshotSchedule`) refuses the same identifier with: a sentence of
/// that operation rather than of the fault, so the two reads of one unknown
/// identifier are worded differently.
fn no_snapshot_schedule_sentence(identifier: &str) -> String {
    format!("No snapshot schedule found for schedule identifier {identifier}")
}

/// RULE 1: the fault's status (400) and code (`SnapshotScheduleNotFound`) are
/// what the model fixes, while the fixed text around the requested identifier is
/// an attribute of the OPERATION — `Schedule '` + the requested identifier +
/// `' not found` for the cluster write that associates a schedule, and `No
/// snapshot schedule found for schedule identifier ` + the requested identifier
/// for the change to a schedule's own definitions.
///
/// The rows differ along what the rule generalises over: an identifier nothing
/// created, a stored identifier in another case (identifiers are not folded, so
/// that names no schedule), a one-character identifier, a long hyphenated one
/// and one carrying digits — the sentence depends on none of it.
#[tokio::test]
async fn an_unknown_snapshot_schedule_is_refused_naming_the_quoted_identifier() {
    let emulator = Emulator::new();
    let cluster = "schedule-wording-cluster";
    serving_cluster(&emulator, "a cluster to associate a schedule with", cluster).await;

    // The control: the one schedule this account holds.
    let held = "held-schedule";
    let created = call(
        &emulator,
        "CreateSnapshotSchedule",
        &vec![
            pair("ScheduleIdentifier", held),
            pair("ScheduleDefinitions.member.1", "rate(12 hours)"),
        ],
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case seed {held}: expected 200, got {} with body {}",
        created.status, created.body
    );

    let rows: Vec<(&str, String)> = vec![
        ("an identifier nothing created", "no-such-schedule".to_string()),
        ("the held identifier in another case", held.to_uppercase()),
        ("a one-character identifier", "s".to_string()),
        (
            "a long hyphenated identifier",
            "nightly-backups-for-the-reporting-cluster".to_string(),
        ),
        ("an identifier carrying digits", "schedule-2024-07".to_string()),
    ];

    for (case, named) in &rows {
        let expected = schedule_not_found_sentence(named);

        let associated = call(
            &emulator,
            "ModifyClusterSnapshotSchedule",
            &vec![
                pair("ClusterIdentifier", cluster),
                pair("ScheduleIdentifier", named),
            ],
        )
        .await;
        assert_refused(case, &associated, 400, "SnapshotScheduleNotFound");
        assert_message(case, &associated, &expected);

        let changed = call(
            &emulator,
            "ModifySnapshotSchedule",
            &vec![
                pair("ScheduleIdentifier", named),
                pair("ScheduleDefinitions.member.1", "rate(6 hours)"),
            ],
        )
        .await;
        assert_refused(case, &changed, 400, "SnapshotScheduleNotFound");
        assert_message(case, &changed, &no_snapshot_schedule_sentence(named));

        // A refused association leaves the cluster on no schedule at all, so the
        // sentence above is the whole of what those calls did.
        let described = emulator
            .call("DescribeClusters", &[("ClusterIdentifier", cluster)])
            .await;
        assert_eq!(
            described.text("SnapshotScheduleIdentifier"),
            None,
            "case {case}: a refused association must leave the cluster on no schedule, got {:?}",
            described.text("SnapshotScheduleIdentifier")
        );
    }

    // A RELEASE takes the cluster off the schedule it is on, so a cluster on no
    // schedule names no schedule for the call to find either: the same modelled
    // not-found fault answers it.
    let released_from_nothing = call(
        &emulator,
        "ModifyClusterSnapshotSchedule",
        &vec![
            pair("ClusterIdentifier", cluster),
            pair("DisassociateSchedule", "true"),
        ],
    )
    .await;
    assert_refused(
        "a release from a cluster on no schedule",
        &released_from_nothing,
        400,
        "SnapshotScheduleNotFound",
    );
    assert_message(
        "a release from a cluster on no schedule",
        &released_from_nothing,
        &format!("Schedule is not associated with Cluster {cluster}"),
    );

    // The control: the schedule this account DOES hold is associated, so the
    // refusals above answer the identifier rather than every association.
    let associated = call(
        &emulator,
        "ModifyClusterSnapshotSchedule",
        &vec![
            pair("ClusterIdentifier", cluster),
            pair("ScheduleIdentifier", held),
        ],
    )
    .await;
    assert_eq!(
        associated.status, 200,
        "case the held schedule: expected 200, got {} with body {}",
        associated.status, associated.body
    );
    let described = emulator
        .call("DescribeClusters", &[("ClusterIdentifier", cluster)])
        .await;
    assert_eq!(
        described.text("SnapshotScheduleIdentifier").as_deref(),
        Some(held),
        "case the held schedule: expected the cluster to report it, got {:?}",
        described.text("SnapshotScheduleIdentifier")
    );
}

// --------------------------------------------- 2. the modify that changes nothing

/// RULE 2: a `ModifyCluster` that asks for no modification is refused 400
/// `InvalidParameterCombination` with the fixed sentence, and the per-member
/// checks are only reached by a request that asks for something.
///
/// The no-op rows differ along the only member such a request can carry: none at
/// all, and a `ClusterType` standing alone — listed, unlisted and in another
/// case — because a cluster type alone resizes nothing. The rows that DO ask for
/// something span a `ClusterType` the service does not publish (one member's
/// value) and a type and count that cannot describe one cluster (parameters that
/// cannot hold together), so the three error classes are told apart by the
/// request and not by the value.
#[tokio::test]
async fn a_modify_cluster_that_asks_for_no_change_is_refused_before_any_value_is_weighed() {
    let emulator = Emulator::new();
    let cluster = "no-op-modify-cluster";
    serving_cluster(&emulator, "a cluster to modify", cluster).await;

    // The sentence has no variable part: the request named nothing to point at.
    let no_modifications = "No modifications were requested";

    let no_op_rows: Vec<(&str, Params)> = vec![
        ("no member beside the cluster identifier", vec![]),
        (
            "an unlisted cluster type alone",
            vec![pair("ClusterType", "triple-node")],
        ),
        (
            "the multi-node cluster type alone",
            vec![pair("ClusterType", "multi-node")],
        ),
        (
            "the single-node cluster type alone",
            vec![pair("ClusterType", "single-node")],
        ),
        (
            "a cluster type in another case alone",
            vec![pair("ClusterType", "MULTI-NODE")],
        ),
    ];

    for (case, extra) in &no_op_rows {
        let mut params = vec![pair("ClusterIdentifier", cluster)];
        params.extend(extra.iter().cloned());
        let answer = call(&emulator, "ModifyCluster", &params).await;
        assert_refused(case, &answer, 400, "InvalidParameterCombination");
        assert_message(case, &answer, no_modifications);
    }

    // Nothing the refusals above touched: the cluster is still the single-node
    // cluster the create made, and still serving.
    let described = emulator
        .call("DescribeClusters", &[("ClusterIdentifier", cluster)])
        .await;
    assert_eq!(
        (
            described.text("ClusterStatus"),
            described.text("NumberOfNodes")
        ),
        (
            Some(state::STATUS_AVAILABLE.to_string()),
            Some("1".to_string())
        ),
        "case the refused no-ops: expected an untouched serving cluster, got body {}",
        described.body
    );

    // A request that DOES ask for something reaches the checks on what it asked
    // for — a different class, with that check's own sentence.
    let enum_sentence = "Invalid cluster type. Cluster type can be one of multi-node or single-node";
    let value_rows: Vec<(&str, Params, &str)> = vec![
        (
            "an unlisted cluster type beside a node type and a count",
            vec![
                pair("ClusterType", "triple-node"),
                pair("NodeType", "ra3.xlplus"),
                pair("NumberOfNodes", "2"),
            ],
            enum_sentence,
        ),
        (
            "an unlisted cluster type beside a count alone",
            vec![
                pair("ClusterType", "triple-node"),
                pair("NumberOfNodes", "2"),
            ],
            enum_sentence,
        ),
    ];

    for (case, extra, sentence) in &value_rows {
        let mut params = vec![pair("ClusterIdentifier", cluster)];
        params.extend(extra.iter().cloned());
        let answer = call(&emulator, "ModifyCluster", &params).await;
        assert_refused(case, &answer, 400, "InvalidParameterValue");
        assert_message(case, &answer, sentence);
    }

    // A type and a count that each stand on their own but cannot describe ONE
    // cluster are parameters this operation cannot honour TOGETHER, which is the
    // combination class rather than either member's value — and this operation
    // words those sentences with no closing period. The rows span both halves of
    // the pair rule and both cluster types.
    let combination_rows: Vec<(&str, Params, &str)> = vec![
        (
            "the multi-node type with one node",
            vec![
                pair("ClusterType", "multi-node"),
                pair("NodeType", "ra3.xlplus"),
                pair("NumberOfNodes", "1"),
            ],
            "Number of nodes for cluster type multi-node must be greater than or equal to 2",
        ),
        (
            "the multi-node type with a node type but no count",
            vec![
                pair("ClusterType", "multi-node"),
                pair("NodeType", "ra3.xlplus"),
            ],
            "Number of nodes must be supplied for cluster type multi-node and must be greater \
             than or equal to 2",
        ),
        (
            "the single-node type with two nodes",
            vec![
                pair("ClusterType", "single-node"),
                pair("NodeType", "ra3.xlplus"),
                pair("NumberOfNodes", "2"),
            ],
            "Number of nodes must be 1 or not be supplied for cluster type single-node",
        ),
    ];

    for (case, extra, sentence) in &combination_rows {
        let mut params = vec![pair("ClusterIdentifier", cluster)];
        params.extend(extra.iter().cloned());
        let answer = call(&emulator, "ModifyCluster", &params).await;
        assert_refused(case, &answer, 400, "InvalidParameterCombination");
        assert_message(case, &answer, sentence);
    }

    // A member named on its own is a modification asked for, so its value is
    // weighed: the refusal is about the value, not about the request being empty.
    let out_of_range = call(
        &emulator,
        "ModifyCluster",
        &vec![
            pair("ClusterIdentifier", cluster),
            pair("AutomatedSnapshotRetentionPeriod", "99"),
        ],
    )
    .await;
    assert_refused(
        "a retention period outside its published range",
        &out_of_range,
        400,
        "InvalidParameterValue",
    );
    assert_ne!(
        out_of_range.text("Message").as_deref(),
        Some(no_modifications),
        "case a retention period outside its published range: expected the value's own refusal, \
         got the no-modifications sentence"
    );

    // The control: one modifiable member is a modification, and it is served and
    // read back — so the refusals above are not "every modify is refused".
    let served = call(
        &emulator,
        "ModifyCluster",
        &vec![
            pair("ClusterIdentifier", cluster),
            pair("AllowVersionUpgrade", "false"),
        ],
    )
    .await;
    assert_eq!(
        served.status, 200,
        "case a modify that changes one setting: expected 200, got {} with body {}",
        served.status, served.body
    );
    let described = emulator
        .call("DescribeClusters", &[("ClusterIdentifier", cluster)])
        .await;
    assert_eq!(
        described.text("AllowVersionUpgrade").as_deref(),
        Some("false"),
        "case a modify that changes one setting: expected the change read back, got {:?}",
        described.text("AllowVersionUpgrade")
    );
}

// ------------------------------------- 3. the duplicate parameter group name

/// RULE 3: the duplicate refusal names the group that already exists under the
/// name it is STORED with — the folded, lower-case form.
///
/// The rows differ along the shape of the name (plain, hyphenated, carrying
/// digits, the longest the documented rule admits) and along the case the losing
/// create spells it in, which is what the rule folds away.
#[tokio::test]
async fn a_duplicate_parameter_group_create_names_the_stored_lower_case_name() {
    let emulator = Emulator::new();
    // The family every group here belongs to, read off the service's own catalog
    // rather than spelled in the row.
    let family = state::parameter_group_family(state::DEFAULT_CLUSTER_VERSION);
    // The longest name the documented rule admits (`ParameterGroupName`: "must be
    // 1 to 255 alphanumeric characters or hyphens", first character a letter).
    let longest = format!("p{}", "g".repeat(state::PARAMETER_GROUP_NAME_RULE.max_len - 1));

    let rows: Vec<(&str, String, String)> = vec![
        ("the same spelling", "pg-plain".to_string(), "pg-plain".to_string()),
        (
            "an upper-case spelling of a stored name",
            "pg-upper".to_string(),
            "PG-UPPER".to_string(),
        ),
        (
            "a mixed-case spelling of a stored name",
            "pg-mixed-case".to_string(),
            "Pg-Mixed-Case".to_string(),
        ),
        (
            "a name carrying digits, spelled in another case",
            "pg2024group".to_string(),
            "Pg2024Group".to_string(),
        ),
        (
            "the longest name the rule admits, spelled in another case",
            longest.clone(),
            longest.to_uppercase(),
        ),
    ];

    for (case, stored, requested) in &rows {
        let create = |name: &str| -> Params {
            vec![
                pair("ParameterGroupName", name),
                pair("ParameterGroupFamily", &family),
                pair("Description", "a duplicate-name probe"),
            ]
        };
        let first = call(&emulator, "CreateClusterParameterGroup", &create(stored)).await;
        assert_eq!(
            first.status, 200,
            "case {case}: the first create must be served, got {} with body {}",
            first.status, first.body
        );

        let duplicate = call(&emulator, "CreateClusterParameterGroup", &create(requested)).await;
        assert_refused(case, &duplicate, 400, "ClusterParameterGroupAlreadyExists");
        assert_message(
            case,
            &duplicate,
            &format!("Parameter group {stored} already exists"),
        );
        // The name the sentence carries is the stored one, which is folded: a
        // message naming the request's own spelling would carry upper case here.
        let message = duplicate.text("Message").unwrap_or_default();
        let named = message
            .strip_prefix("Parameter group ")
            .and_then(|rest| rest.strip_suffix(" already exists"))
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            named,
            named.to_lowercase(),
            "case {case}: expected the stored (lower-case) name in the message, got {message:?}"
        );
        assert_eq!(
            named, *stored,
            "case {case}: expected the message to name the stored group, got {message:?}"
        );

        // The refused create left the one group it collided with alone.
        let described = call(
            &emulator,
            "DescribeClusterParameterGroups",
            &vec![pair("ParameterGroupName", stored)],
        )
        .await;
        assert_eq!(
            described.text("ParameterGroupName").as_deref(),
            Some(stored.as_str()),
            "case {case}: expected the stored group to survive, got body {}",
            described.body
        );
    }
}
