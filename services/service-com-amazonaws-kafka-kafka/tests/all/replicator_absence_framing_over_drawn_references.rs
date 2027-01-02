// SPDX-License-Identifier: CC0-1.0

//! WHICH text Amazon MSK states a REPLICATOR reference it resolves no replicator for in,
//! read where a client reads it (the shared `kafka_harness` router) and driven over
//! references DRAWN from the whole space of well-formed replicator ARNs rather than over a
//! hand-written list of them.
//!
//! RULE: a reference this endpoint resolves no replicator for is reported as the ABSENCE it
//! is, and this service states an absence in ONE sentence and nothing else. So a well-formed
//! reference this endpoint resolves no replicator for is HTTP 404 `NotFoundException` whose
//! message is that one fixed not-found sentence, stated behind the
//! `Invalid parameter <member>: ` framing this surface puts in front of every refusal it
//! makes about one of its own parameters, with `replicatorArn` — the
//! wire name of the required `@httpLabel` `ReplicatorArn` that both
//! `GET /replication/v1/replicators/{ReplicatorArn}` and
//! `DELETE /replication/v1/replicators/{ReplicatorArn}` bind — named in `invalidParameter`
//! (`NotFoundException$InvalidParameter`, "The parameter that caused the error") as well. A
//! cluster-keyed reader resolving a reference of that very form answers the same sentence bare
//! and names the member IT carries. (That reader is governed
//! by the target cluster's own resource-based policy, which a target in ANOTHER account
//! carries none of, so the edge rows name the caller's own account — what such a cross-account
//! target is answered instead is `absent_resource_refusal_class`'s rule.)
//!
//! The invariant is checked over DRAWN references because the rule generalises over a value
//! space rather than over a catalogue: nothing of a replicator ARN is read but its SHAPE —
//! `arn:<partition>:kafka:<region>:<account>:replicator/<name>/<identifier>` — so the
//! partition, the Region and the account it names and the two segments it spells must make
//! no difference to the answer, in whichever Region the endpoint serves and whether or not
//! the request also quotes a `currentVersion`. Asserting the WHOLE message against text
//! written out here is also what pins "no part of the request reaches the refusal": a
//! message equal to the fixed one carries none of the drawn ARN.
//!
//! The seed is fixed and named in every assertion, the case count is bounded, and the
//! generator persists nothing to disk.

use proptest::strategy::{Strategy, ValueTree};
use proptest::test_runner::{Config, RngAlgorithm, TestRng, TestRunner};

use crate::kafka_harness::{pct, Emulator, Reply, ACCOUNT, REGION};

/// The sentence this service states about a resource it holds nothing for, written out here
/// rather than imported, so an assertion cannot agree with a constant that is wrong (the
/// apostrophe is U+2019, the TYPOGRAPHIC one, as the service writes it).
const ABSENT_SENTENCE: &str = "The requested resource doesn\u{2019}t exist.";

/// The wire name of the member every replicator operation carries its target's ARN in.
const REPLICATOR_ARN_MEMBER: &str = "replicatorArn";

/// The wire name of the member a cluster-keyed reader carries its target's ARN in.
const CLUSTER_ARN_MEMBER: &str = "clusterArn";

/// The framing the replicator surface states what it refuses about one of its
/// own parameters behind — an absence among them, where every family the cluster plane
/// serves states the sentence bare.
const PARAMETER_FAULT_FRAMING: &str = "Invalid parameter";

/// A `CurrentVersion` of the shape this service mints, for the drawn cases whose delete
/// quotes one beside the reference — which is never what an unresolvable reference is
/// answered about.
const VERSION_TOKEN: &str = "K3AEGXETSR30VB";

/// How many drawn references the invariant is checked over: bounded, so the suite stays one
/// unit of work rather than a search.
const DRAWN_CASES: usize = 16;

/// The seed the references are drawn from — fixed, so a failing case is reproducible, and
/// named in every assertion it drives. `TestRng::from_seed` takes 32 bytes.
const DRAWN_SEED: &str = "kafka-replicator-absence-framing";

/// The partitions AWS publishes ARNs under (`arn:<partition>:…`), of which this service
/// reads only that the field is not empty.
const PARTITIONS: [&str; 3] = ["aws", "aws-cn", "aws-us-gov"];

/// The bytes a drawn name or identifier segment is spelled with: ASCII letters, digits and
/// the two word separators an AWS resource name carries. No `/`, which would make the value
/// a differently shaped resource path rather than a replicator reference.
const SEGMENT_BYTES: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_";

/// The Regions a drawn ARN may name and a drawn case may be served by: the one this harness
/// serves by default beside Regions of the other partitions, so a case is answered by an
/// endpoint that could hold the replicator and by one that could not.
fn regions() -> [&'static str; 5] {
    [
        REGION,
        "eu-central-1",
        "ap-southeast-2",
        "cn-north-1",
        "us-gov-west-1",
    ]
}

/// One drawn reference: every field of a well-formed replicator ARN, plus whether the delete
/// that resolves it also quotes a version.
#[derive(Debug, Clone)]
struct DrawnReference {
    partition: &'static str,
    region: &'static str,
    account: String,
    name: String,
    identifier: String,
    quotes_version: bool,
}

impl DrawnReference {
    /// The ARN itself, in the form this service mints replicator ARNs in.
    fn arn(&self) -> String {
        format!(
            "arn:{}:kafka:{}:{}:replicator/{}/{}",
            self.partition, self.region, self.account, self.name, self.identifier
        )
    }

    /// The endpoints this case is driven against: the one this harness serves by default
    /// and, when the ARN names another Region, that Region's own.
    fn endpoints(&self) -> Vec<&'static str> {
        if self.region == REGION {
            vec![REGION]
        } else {
            vec![REGION, self.region]
        }
    }

    /// A reference of the SAME form in the caller's own account and in the Region the
    /// endpoint answering serves, for the edge row: what a cluster-keyed reader states about
    /// a reference it resolves to nothing.
    fn own_account_reference(&self, endpoint: &str) -> String {
        format!(
            "arn:aws:kafka:{endpoint}:{ACCOUNT}:replicator/{}/{}",
            self.name, self.identifier
        )
    }

    /// The replicator-keyed requests that resolve this reference on their own path, as
    /// `(operation, method, URI)`.
    fn requests(&self, arn: &str) -> Vec<(&'static str, &'static str, String)> {
        let uri = format!("/replication/v1/replicators/{}", pct(arn));
        let delete = if self.quotes_version {
            (
                "DeleteReplicator quoting a currentVersion",
                "DELETE",
                format!("{uri}?currentVersion={VERSION_TOKEN}"),
            )
        } else {
            ("DeleteReplicator", "DELETE", uri.clone())
        };
        vec![("DescribeReplicator", "GET", uri), delete]
    }
}

/// One drawn segment, spelled from [`SEGMENT_BYTES`].
fn segment(indices: &[usize]) -> String {
    indices
        .iter()
        .map(|index| char::from(SEGMENT_BYTES[*index]))
        .collect()
}

/// The drawn references: any partition, any of the Regions above, the caller's own account
/// or any other 12-digit account id (the form of an AWS account id), and name and identifier
/// segments of any length and spelling this service's ARN form admits.
fn drawn_references() -> Vec<DrawnReference> {
    assert_eq!(
        DRAWN_SEED.len(),
        32,
        "seed {DRAWN_SEED:?}: the generator's seed is 32 bytes, got {}",
        DRAWN_SEED.len()
    );
    let mut runner = TestRunner::new_with_rng(
        Config {
            // The case count is this function's own; what the configuration contributes is
            // that no failure is persisted to disk.
            failure_persistence: None,
            ..Config::default()
        },
        TestRng::from_seed(RngAlgorithm::ChaCha, DRAWN_SEED.as_bytes()),
    );

    let strategy = (
        0usize..PARTITIONS.len(),
        0usize..regions().len(),
        0u64..1_000_000_000_000,
        proptest::collection::vec(0usize..SEGMENT_BYTES.len(), 1..=24),
        proptest::collection::vec(0usize..SEGMENT_BYTES.len(), 1..=36),
        proptest::bool::ANY,
        proptest::bool::ANY,
    );
    (0..DRAWN_CASES)
        .map(|case| {
            let (partition, region, account, name, identifier, quotes_version, own_account) =
                strategy
                    .new_tree(&mut runner)
                    .unwrap_or_else(|error| {
                        panic!("seed {DRAWN_SEED:?}: case {case} could not be generated: {error}")
                    })
                    .current();
            DrawnReference {
                partition: PARTITIONS[partition],
                region: regions()[region],
                // The caller's own account, or any other: an AWS account id is twelve
                // digits, and which account an ARN names is not read either.
                account: if own_account {
                    ACCOUNT.to_string()
                } else {
                    format!("{account:012}")
                },
                name: segment(&name),
                identifier: segment(&identifier),
                quotes_version,
            }
        })
        .collect()
}

/// Assert `reply` reported the absence the rule calls for: the status and class the model
/// gives the shape, the service's one sentence as the message — behind the parameter-fault
/// framing on the surface that has one — and `member` named in `invalidParameter`.
fn assert_absent(reply: &Reply, case: &str, member: &str, framed: bool) {
    let expected = if framed {
        format!("{PARAMETER_FAULT_FRAMING} {member}: {ABSENT_SENTENCE}")
    } else {
        ABSENT_SENTENCE.to_string()
    };
    assert_eq!(
        (reply.status, reply.error_code(), reply.error_message()),
        (404, "NotFoundException", expected.as_str()),
        "case {case}: expected 404 NotFoundException {expected:?}, got {} {}",
        reply.status,
        reply.body
    );
    assert_eq!(
        reply.at("/invalidParameter").as_str(),
        Some(member),
        "case {case}: expected the refusal to name {member:?} at fault, got {}",
        reply.body
    );
    assert!(
        reply.error_message().ends_with(ABSENT_SENTENCE),
        "case {case}: expected the service's absence sentence intact, got {:?}",
        reply.error_message()
    );
}

/// RULE: every replicator-keyed operation answers a drawn reference that resolves to no
/// replicator with the service's one fixed sentence behind that surface's framing of the
/// member at fault, which `invalidParameter` names too — whatever the ARN's partition,
/// Region, account, name and
/// identifier are, whichever endpoint answers, and whether or not a version is quoted beside
/// it — and the cluster-keyed reader of the SAME value answers that same sentence bare, naming
/// its own member.
#[tokio::test(flavor = "current_thread")]
async fn a_drawn_replicator_reference_that_resolves_to_nothing_names_the_member_at_fault() {
    let emulator = Emulator::new();
    let drawn = drawn_references();
    assert_eq!(
        drawn.len(),
        DRAWN_CASES,
        "seed {DRAWN_SEED:?}: expected {DRAWN_CASES} drawn references, got {}",
        drawn.len()
    );

    for (index, reference) in drawn.into_iter().enumerate() {
        let arn = reference.arn();
        let drawn_case = format!("seed {DRAWN_SEED:?} / case {index}: {reference:?}");
        for endpoint in reference.endpoints() {
            for (operation, method, uri) in reference.requests(&arn) {
                let case = format!("{drawn_case} / {operation} at {endpoint}");
                let reply = emulator.call_in(endpoint, method, &uri, None).await;
                assert_absent(&reply, &case, REPLICATOR_ARN_MEMBER, true);
            }
            // The EDGE of the rule, on a reference of the same form: a cluster-keyed reader
            // resolves every MSK resource ARN as the cluster reference it was handed, and
            // reports the absence in the service's same one sentence, naming the member IT
            // carries.
            let edge = reference.own_account_reference(endpoint);
            let case = format!("{drawn_case} / DescribeClusterV2 on {edge} at {endpoint}");
            let reply = emulator
                .call_in(
                    endpoint,
                    "GET",
                    &format!("/api/v2/clusters/{}", pct(&edge)),
                    None,
                )
                .await;
            assert_absent(&reply, &case, CLUSTER_ARN_MEMBER, false);
        }
    }
}
