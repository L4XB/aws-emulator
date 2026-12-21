// SPDX-License-Identifier: CC0-1.0

//! What an identifier member carrying more characters than its documented
//! maximum is refused with, end to end over the awsQuery wire.
//!
//! The RULE asserted here: a request whose identifier member holds more
//! characters than that member's documented maximum is refused on the request
//! alone with the validator's own fixed sentence — "The parameter <member> is
//! not a valid identifier because it is longer than <maximum> characters." —
//! whose only variable parts are the member the validator names and the
//! documented maximum, so the offending value appears nowhere in it and the
//! sentence is the same length whatever was sent. The LENGTH is judged before
//! the rest of the identifier grammar, so a value that breaks both is refused
//! for being too long; a value AT the maximum is served and the resource is
//! minted under exactly that name.
//!
//! The rows span what the rule generalises over: the member and the operation
//! that judges it (a create that MINTS a name, a modify that renames, a delete
//! that names the snapshot it takes on the way out), the documented maximum
//! itself (63 and 255 characters), and the FORM of the over-long value (just
//! past the bound, far past it, and past it while also breaking the grammar's
//! hyphen rules). Each maximum is read off the rule the crate documents it on,
//! whose source sentence that rule cites, rather than restated here.
//!
//! The expected sentence is spelled out in this suite rather than taken from the
//! crate under test, so wording that drifts fails here.

use service_com_amazonaws_redshift_redshiftserviceversion20121201::state;

use crate::cluster_lifecycle::{all_text, assert_refusal, Answer, Emulator, HARNESS_MASTER_PASSWORD};

/// The fixed sentence a value past an identifier's documented maximum is
/// refused with: the member the validator names and the maximum are its only
/// variable parts.
fn too_long_message(parameter: &str, max_len: usize) -> String {
    format!(
        "The parameter {parameter} is not a valid identifier because it is longer than {max_len} \
         characters."
    )
}

/// A well-formed identifier of exactly `len` characters: a leading letter and
/// then lower-case letters, which every rule below admits.
fn identifier_of_length(len: usize) -> String {
    std::iter::once('c')
        .chain(std::iter::repeat_n('x', len - 1))
        .collect()
}

/// One member the rule covers, and the request that carries it.
struct Member {
    /// The operation whose validator judges the member.
    action: &'static str,
    /// The input member the over-long value is sent as, and the name the
    /// refusal has to report.
    member: &'static str,
    /// The documented maximum of that member, read off the rule the crate
    /// states it on.
    max_len: usize,
    /// The other parameters the request has to carry to reach the validator.
    others: &'static [(&'static str, &'static str)],
}

/// The cluster the rows that address one name, so the refusal cannot be a
/// missing cluster.
const HOST_CLUSTER: &str = "identifier-length-host";

/// An Amazon SNS topic ARN shaped the way the subscription write expects one, so
/// the subscription row reaches the name validator.
const TOPIC_ARN: &str = "arn:aws:sns:us-west-2:000000000000:redshift-events";

/// POST one action with owned parameters.
async fn call(emulator: &Emulator, action: &str, params: &[(String, String)]) -> Answer {
    let borrowed: Vec<(&str, &str)> = params
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    emulator.call(action, &borrowed).await
}

#[tokio::test]
async fn an_identifier_past_its_documented_maximum_is_refused_with_the_validator_sentence() {
    let emulator = Emulator::new();
    let created = emulator.create_minimal(HOST_CLUSTER).await;
    assert_eq!(
        created.status, 200,
        "case seed {HOST_CLUSTER}: expected 200, got {} with body {}",
        created.status, created.body
    );

    // Every member of the service judged under the shared identifier rule that
    // one request can reach, with the maximum each rule documents.
    let members = [
        Member {
            action: "CreateCluster",
            member: "ClusterIdentifier",
            max_len: state::CLUSTER_IDENTIFIER_RULE.max_len,
            others: &[
                ("NodeType", "ra3.xlplus"),
                ("MasterUsername", "admin"),
                ("MasterUserPassword", HARNESS_MASTER_PASSWORD),
            ],
        },
        Member {
            action: "ModifyCluster",
            member: "NewClusterIdentifier",
            max_len: state::CLUSTER_IDENTIFIER_RULE.max_len,
            others: &[("ClusterIdentifier", HOST_CLUSTER)],
        },
        Member {
            action: "CreateClusterSnapshot",
            member: "SnapshotIdentifier",
            max_len: state::SNAPSHOT_IDENTIFIER_RULE.max_len,
            others: &[("ClusterIdentifier", HOST_CLUSTER)],
        },
        Member {
            action: "DeleteCluster",
            member: "FinalClusterSnapshotIdentifier",
            max_len: state::SNAPSHOT_IDENTIFIER_RULE.max_len,
            others: &[("ClusterIdentifier", HOST_CLUSTER)],
        },
        Member {
            action: "CreateEventSubscription",
            member: "SubscriptionName",
            max_len: state::EVENT_SUBSCRIPTION_NAME_RULE.max_len,
            others: &[("SnsTopicArn", TOPIC_ARN)],
        },
        Member {
            action: "CreateSnapshotCopyGrant",
            member: "SnapshotCopyGrantName",
            max_len: state::SNAPSHOT_COPY_GRANT_NAME_RULE.max_len,
            others: &[],
        },
        Member {
            action: "CreateSnapshotSchedule",
            member: "ScheduleIdentifier",
            max_len: state::SNAPSHOT_SCHEDULE_IDENTIFIER_MAX_LEN,
            others: &[("ScheduleDefinitions.ScheduleDefinition.1", "rate(12 hours)")],
        },
    ];

    for member in members {
        let max_len = member.max_len;
        let expected = too_long_message(member.member, max_len);
        // The forms one value can be over-long in: just past the bound, far past
        // it, and past it while ALSO breaking the grammar's hyphen rules — the
        // length is judged first, so all three carry the length sentence.
        let over_long = [
            (
                "one character past the maximum",
                identifier_of_length(max_len + 1),
            ),
            (
                "far past the maximum",
                identifier_of_length(max_len + 128),
            ),
            (
                "past the maximum and ending in a hyphen",
                format!("{}-", identifier_of_length(max_len)),
            ),
            (
                "past the maximum with two consecutive hyphens",
                format!("{}--", identifier_of_length(max_len - 1)),
            ),
        ];
        for (why, value) in over_long {
            let case = format!("{} with {why}", member.action);
            assert!(
                value.chars().count() > max_len,
                "case {case}: the row must send more than {max_len} characters, got {}",
                value.chars().count()
            );
            let mut params: Vec<(String, String)> = member
                .others
                .iter()
                .map(|(name, other)| ((*name).to_string(), (*other).to_string()))
                .collect();
            params.push((member.member.to_string(), value.clone()));
            let answer = call(&emulator, member.action, &params).await;
            assert_eq!(
                answer.text("Message").as_deref(),
                Some(expected.as_str()),
                "case {case}: expected the message {expected:?}, got {:?} with body {}",
                answer.text("Message"),
                answer.body
            );
            assert_eq!(
                answer.status, 400,
                "case {case}: expected 400, got {} with body {}",
                answer.status, answer.body
            );
            // Nothing of the rejected value is echoed, so the sentence a caller
            // matches on is bounded however long the value was.
            let message = answer.text("Message").unwrap_or_default();
            assert!(
                !message.contains(&value),
                "case {case}: expected the refusal to carry nothing of the value, got {message:?}"
            );
        }
    }

    // The operation the recorded refusal belongs to answers it under the error
    // code that operation's parameter faults carry.
    let final_id = format!(
        "{}-",
        identifier_of_length(state::SNAPSHOT_IDENTIFIER_RULE.max_len)
    );
    let refused = emulator
        .call(
            "DeleteCluster",
            &[
                ("ClusterIdentifier", HOST_CLUSTER),
                ("FinalClusterSnapshotIdentifier", &final_id),
            ],
        )
        .await;
    assert_refusal(
        "DeleteCluster with an over-long final snapshot identifier",
        &refused,
        400,
        "InvalidParameterValue",
        &too_long_message(
            "FinalClusterSnapshotIdentifier",
            state::SNAPSHOT_IDENTIFIER_RULE.max_len,
        ),
    );
    // The refused delete left the cluster alone.
    let survivors = emulator.call("DescribeClusters", &[]).await;
    assert_eq!(
        all_text(&survivors.body, "ClusterIdentifier"),
        vec![HOST_CLUSTER.to_string()],
        "case a refused delete: the cluster must stay in the store, got body {}",
        survivors.body
    );
}

#[tokio::test]
async fn an_identifier_at_its_documented_maximum_is_served_under_exactly_that_name() {
    let emulator = Emulator::new();

    // A cluster named at the documented maximum of a cluster identifier is
    // created, and reported back under exactly the name it was asked for.
    let cluster = identifier_of_length(state::CLUSTER_IDENTIFIER_RULE.max_len);
    let created = emulator.create_minimal(&cluster).await;
    assert_eq!(
        created.status, 200,
        "case a cluster identifier at the maximum: expected 200, got {} with body {}",
        created.status, created.body
    );
    let described = emulator
        .call("DescribeClusters", &[("ClusterIdentifier", &cluster)])
        .await;
    assert_eq!(
        (described.status, all_text(&described.body, "ClusterIdentifier")),
        (200, vec![cluster.clone()]),
        "case a cluster identifier at the maximum: expected the cluster read back under that \
         name, got {} with body {}",
        described.status,
        described.body
    );

    // The delete's final snapshot, named at the documented maximum of a snapshot
    // identifier, is taken under exactly that name.
    let final_snapshot = identifier_of_length(state::SNAPSHOT_IDENTIFIER_RULE.max_len);
    let deleted = emulator
        .call(
            "DeleteCluster",
            &[
                ("ClusterIdentifier", &cluster),
                ("FinalClusterSnapshotIdentifier", &final_snapshot),
            ],
        )
        .await;
    assert_eq!(
        deleted.status, 200,
        "case a final snapshot identifier at the maximum: expected 200, got {} with body {}",
        deleted.status, deleted.body
    );
    let snapshots = emulator.call("DescribeClusterSnapshots", &[]).await;
    assert_eq!(
        all_text(&snapshots.body, "SnapshotIdentifier"),
        vec![final_snapshot.clone()],
        "case a final snapshot identifier at the maximum: expected the snapshot under exactly \
         that name, got body {}",
        snapshots.body
    );
}
