// SPDX-License-Identifier: CC0-1.0

//! Two rules a submitted `ReplicationConfiguration` has to satisfy that are about the
//! CONTAINERS a rule names rather than about one member's value.
//!
//! The rules under test:
//!
//! * a tag predicate matches ONE key to one value ("the rule applies only to objects that have
//!   the tag in their tag set", `ReplicationRuleFilter$Tag`), so a container of such predicates
//!   naming one key twice states two values for the same key — a selection no object can
//!   satisfy and S3 cannot read. Such a configuration is refused `InvalidRequest` (HTTP 400,
//!   "Duplicate Tag Keys are not allowed.") and nothing is stored. The scope is the CONTAINER:
//!   the conjunction's own predicate list and the `Or` of an exclusion each name their keys
//!   once, while a key named in a conjunction and again under an exclusion states what the
//!   rule selects and what it leaves out, which is a selection S3 carries out;
//! * `ReplicationRule$ExistingObjectReplication` "is no longer supported. To replicate existing
//!   objects, see Replicating existing objects with S3 Batch Replication" (that member's own
//!   documentation), so a put naming the container does not validate against the schema S3
//!   publishes for this payload, whatever `Status` it states: `MalformedXML` (HTTP 400).
//!
//! What the rules generalise over, and what the rows below therefore differ along: which
//! container the repeated key is named in, how many predicates it carries, whether the repeated
//! values agree, the case of the keys (a tag key is matched as written, so two spellings are two
//! keys), which status the unsupported container states, and which rule of a configuration
//! carries the fault — with accepted rows beside the refused ones.
//!
//! Every assertion drives a real HTTP request through the router (the harness
//! [`super::bucket_lifecycle`] owns), so what is pinned is the wire behaviour.

use service_com_amazonaws_s3_amazons3::state::{
    DUPLICATE_TAG_KEYS_MESSAGE, INVALID_REQUEST_CODE, MALFORMED_XML_CODE, MALFORMED_XML_MESSAGE,
};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send, Answer};
use super::object_and_tagging_roundtrip::text;

/// The `Role` every configuration here names.
const ROLE: &str = "arn:aws:iam::000000000000:role/s3-replication-role";

/// The destination every rule here replicates into.
const DESTINATION: &str = "replication-containers-destination";

/// What a row expects of the put: the configuration is stored, or refused with this code and
/// this sentence.
#[derive(Debug, Clone)]
enum Outcome {
    /// S3 records the configuration: HTTP 200 and an empty body.
    Stored,
    /// S3 refuses it: HTTP 400 with this code and this message.
    Refused {
        /// The `<Code>` of the error document.
        code: &'static str,
        /// The `<Message>` beside it.
        message: &'static str,
    },
}

/// One row: what the rules of the payload are, and what the put must answer.
#[derive(Debug, Clone)]
struct Case {
    /// What the row is about, named in every assertion.
    case: &'static str,
    /// The `<Rule>` elements of the payload, spelled as a client's XML writer spells them.
    rules: Vec<String>,
    /// What the put must answer.
    outcome: Outcome,
}

/// A `<Tag>` predicate.
fn tag(key: &str, value: &str) -> String {
    format!("<Tag><Key>{key}</Key><Value>{value}</Value></Tag>")
}

/// One `<Rule>` of the LATER schema — the one scoped by a `Filter`, which carries the
/// `Priority` and `DeleteMarkerReplication` that schema requires — scoped by `filter` and
/// carrying `members` after its `Status`.
fn rule(id: &str, filter: &str, members: &str) -> String {
    format!(
        "<Rule><ID>{id}</ID><Priority>1</Priority>{filter}<Status>Enabled</Status>{members}\
         <Destination><Bucket>arn:aws:s3:::{DESTINATION}</Bucket></Destination>\
         <DeleteMarkerReplication><Status>Disabled</Status></DeleteMarkerReplication></Rule>"
    )
}

/// The rows both rules are read over.
fn rows() -> Vec<Case> {
    let duplicate = Outcome::Refused {
        code: INVALID_REQUEST_CODE,
        message: DUPLICATE_TAG_KEYS_MESSAGE,
    };
    let malformed = Outcome::Refused {
        code: MALFORMED_XML_CODE,
        message: MALFORMED_XML_MESSAGE,
    };
    vec![
        Case {
            case: "a conjunction naming one tag key twice, with different values",
            rules: vec![rule(
                "and-repeated-key",
                &format!(
                    "<Filter><And><Prefix>logs/</Prefix>{}{}</And></Filter>",
                    tag("stage", "live"),
                    tag("stage", "test")
                ),
                "",
            )],
            outcome: duplicate.clone(),
        },
        Case {
            case: "a conjunction naming one tag key twice with the same value",
            rules: vec![rule(
                "and-repeated-pair",
                &format!(
                    "<Filter><And>{}{}</And></Filter>",
                    tag("stage", "live"),
                    tag("stage", "live")
                ),
                "",
            )],
            outcome: duplicate.clone(),
        },
        Case {
            case: "a conjunction of three predicates, two of them on one key",
            rules: vec![rule(
                "and-three-predicates",
                &format!(
                    "<Filter><And>{}{}{}</And></Filter>",
                    tag("stage", "live"),
                    tag("team", "ops"),
                    tag("team", "sre")
                ),
                "",
            )],
            outcome: duplicate.clone(),
        },
        Case {
            case: "an exclusion's Or naming one tag key twice",
            rules: vec![rule(
                "not-or-repeated-key",
                &format!(
                    "<Filter><Not><Or>{}{}</Or></Not></Filter>",
                    tag("stage", "live"),
                    tag("stage", "test")
                ),
                "",
            )],
            outcome: duplicate.clone(),
        },
        Case {
            case: "a conjunction's own exclusion naming one tag key twice",
            rules: vec![rule(
                "and-not-or-repeated-key",
                &format!(
                    "<Filter><And><Prefix>logs/</Prefix><Not><Or>{}{}</Or></Not></And></Filter>",
                    tag("team", "ops"),
                    tag("team", "sre")
                ),
                "",
            )],
            outcome: duplicate.clone(),
        },
        Case {
            case: "the SECOND rule of a configuration repeats a key",
            rules: vec![
                rule(
                    "first-rule",
                    &format!("<Filter><And><Prefix>a/</Prefix>{}</And></Filter>", tag("stage", "live")),
                    "",
                ),
                format!(
                    "<Rule><ID>second-rule</ID><Priority>2</Priority>\
                     <Filter><And>{}{}</And></Filter><Status>Enabled</Status>\
                     <Destination><Bucket>arn:aws:s3:::{DESTINATION}</Bucket></Destination>\
                     <DeleteMarkerReplication><Status>Disabled</Status>\
                     </DeleteMarkerReplication></Rule>",
                    tag("team", "ops"),
                    tag("team", "sre")
                ),
            ],
            outcome: duplicate,
        },
        Case {
            case: "a conjunction naming two tag keys",
            rules: vec![rule(
                "and-two-keys",
                &format!(
                    "<Filter><And><Prefix>logs/</Prefix>{}{}</And></Filter>",
                    tag("stage", "live"),
                    tag("team", "ops")
                ),
                "",
            )],
            outcome: Outcome::Stored,
        },
        Case {
            case: "a conjunction naming two keys that differ only in case",
            rules: vec![rule(
                "and-cased-keys",
                &format!(
                    "<Filter><And>{}{}</And></Filter>",
                    tag("stage", "live"),
                    tag("Stage", "test")
                ),
                "",
            )],
            outcome: Outcome::Stored,
        },
        Case {
            case: "a key a conjunction selects by and an exclusion leaves out",
            rules: vec![rule(
                "and-not-same-key",
                &format!(
                    "<Filter><And>{}<Not>{}</Not></And></Filter>",
                    tag("stage", "live"),
                    tag("stage", "test")
                ),
                "",
            )],
            outcome: Outcome::Stored,
        },
        Case {
            case: "an existing-object replication the service no longer accepts, enabled",
            rules: vec![rule(
                "existing-objects-enabled",
                "<Filter><Prefix>logs/</Prefix></Filter>",
                "<ExistingObjectReplication><Status>Enabled</Status></ExistingObjectReplication>",
            )],
            outcome: malformed.clone(),
        },
        Case {
            case: "an existing-object replication stating the other status",
            rules: vec![rule(
                "existing-objects-disabled",
                "<Filter><Prefix>logs/</Prefix></Filter>",
                "<ExistingObjectReplication><Status>Disabled</Status></ExistingObjectReplication>",
            )],
            outcome: malformed,
        },
        Case {
            case: "a rule naming no existing-object replication at all",
            rules: vec![rule(
                "no-existing-objects",
                "<Filter><Prefix>logs/</Prefix></Filter>",
                "",
            )],
            outcome: Outcome::Stored,
        },
    ]
}

/// The configuration payload for `rules`.
fn payload(rules: &[String]) -> String {
    let rules: String = rules.concat();
    format!("<ReplicationConfiguration><Role>{ROLE}</Role>{rules}</ReplicationConfiguration>")
}

/// `PUT /<bucket>?replication` — `PutBucketReplication`.
async fn put_replication(router: &MultiServiceRouter, bucket: &str, rules: &[String]) -> Answer {
    send(
        router,
        "PUT",
        &format!("/{bucket}?replication"),
        &[],
        &payload(rules),
    )
    .await
}

/// `GET /<bucket>?replication` — `GetBucketReplication`.
async fn get_replication(router: &MultiServiceRouter, bucket: &str) -> Answer {
    send(router, "GET", &format!("/{bucket}?replication"), &[], "").await
}

/// A bucket with versioning enabled, which is the state a replication configuration requires
/// of both ends of a replication.
async fn versioned_bucket(router: &MultiServiceRouter, name: &str) {
    let created = send(router, "PUT", &format!("/{name}"), &[], "").await;
    assert_eq!(
        created.status, 200,
        "the bucket {name:?} must be created first, got {} with {:?}",
        created.status,
        text(&created)
    );
    let versioned = send(
        router,
        "PUT",
        &format!("/{name}?versioning"),
        &[],
        "<VersioningConfiguration><Status>Enabled</Status></VersioningConfiguration>",
    )
    .await;
    assert_eq!(
        versioned.status, 200,
        "versioning must be enabled on {name:?}, got {} with {:?}",
        versioned.status,
        text(&versioned)
    );
}

/// RULE: a container of tag predicates names each key once, and a rule may not ask for the
/// existing objects of the bucket to be replicated — each refusal records nothing.
#[tokio::test]
async fn a_configuration_is_read_over_the_containers_its_rules_name() {
    let router = router();
    versioned_bucket(&router, DESTINATION).await;
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let bucket = format!("replication-containers-source-{index}");
        versioned_bucket(&router, &bucket).await;
        let answer = put_replication(&router, &bucket, &row.rules).await;
        match row.outcome {
            Outcome::Stored => {
                assert_eq!(
                    answer.status, 200,
                    "case {case:?}: expected the put to answer 200, got {} with {:?}",
                    answer.status,
                    text(&answer)
                );
                let read = get_replication(&router, &bucket).await;
                assert_eq!(
                    read.status, 200,
                    "case {case:?}: the stored configuration must read back, got {} with {:?}",
                    read.status,
                    text(&read)
                );
            }
            Outcome::Refused { code, message } => {
                let body = text(&answer);
                assert_eq!(
                    (answer.status, answer.error_code(), answer.error_message()),
                    (400, code.to_string(), message.to_string()),
                    "case {case:?}: expected HTTP 400 {code:?} {message:?}, got {} with {body:?}",
                    answer.status
                );
                let read = get_replication(&router, &bucket).await;
                assert_eq!(
                    read.status, 404,
                    "case {case:?}: a refused put records nothing, got {} with {:?}",
                    read.status,
                    text(&read)
                );
            }
        }
    }
}
