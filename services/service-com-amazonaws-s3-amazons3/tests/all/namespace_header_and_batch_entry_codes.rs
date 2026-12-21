// SPDX-License-Identifier: CC0-1.0

//! The ERROR CODE a refusal carries, for the two places S3 answers one with words of its own:
//!
//! 1. A `CreateBucket` whose `x-amz-bucket-namespace` header states a value outside the set
//!    `BucketNamespace` publishes is refused 400 `InvalidNamespaceHeader`, with the sentence
//!    naming the header, echoing the value as sent and then listing the namespaces a create
//!    may ask for — and nothing is created. Every value the enum DOES publish is served, so
//!    the refusal is about the value rather than about the header.
//! 2. A per-identifier failure of a batch `DeleteObjects` addressed to a GENERAL PURPOSE
//!    bucket is reported in an `<Error>` entry whose `<Code>` is an S3 error code — "a string
//!    that uniquely identifies an error condition … meant to be read and understood by
//!    programs that detect and handle errors by type"
//!    (`smithy_query(query="doc",shape="Error",member="Code")`) — and not the HTTP status line
//!    of a refusal, which is what a DIRECTORY bucket writes there instead (pinned by the
//!    `directory_bucket_batch_delete_entry_codes` suite). The entity tag one identifier may
//!    carry is served by every kind of bucket (`ObjectIdentifier$ETag` carries none of the
//!    "only supported for directory buckets" notes its `LastModifiedTime` and `Size` siblings
//!    do), so on a general purpose bucket each identifier is judged against the version it
//!    addresses: a tag that holds deletes the object in the same batch as the identifiers that
//!    carry no condition, and one that does not hold is that key's own `PreconditionFailed`
//!    entry with its object left exactly as it was.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the
//! wire behaviour: status, error code, error message, and what the addressed resource holds
//! afterwards.

use service_com_amazonaws_s3_amazons3::state::{
    batch_delete_precondition_code, invalid_namespace_header_message, BUCKET_NAMESPACE_VALUES,
    INVALID_NAMESPACE_HEADER_CODE, PRECONDITION_FAILED_MESSAGE,
};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{create_bucket, elements_of, head_bucket, router, send, Answer};
use super::object_and_tagging_roundtrip::{bucket, get_object, put_object, text};

/// The XML namespace botocore puts on an S3 request payload.
const XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The account every caller of this emulator speaks for, which is the account an
/// account-regional bucket name has to state to be the caller's own namespace.
fn caller_account() -> &'static str {
    engine::emulator_account_id()
}

#[tokio::test]
async fn a_namespace_header_outside_its_published_set_is_refused_by_its_own_code() {
    let router = router();

    // The rows differ along HOW the value misses the published set: a near miss of each
    // published value, each published value in the wrong case, a separator spelled another
    // way, both values at once, a value from another member's vocabulary, and no value at
    // all. The published values themselves come from the model
    // (`smithy_query(query="shape",shape="BucketNamespace")`, re-exported as
    // `BUCKET_NAMESPACE_VALUES`), so the near misses are derived from it rather than written
    // out a second time.
    let mut values: Vec<String> = Vec::new();
    for published in BUCKET_NAMESPACE_VALUES {
        values.push(published.to_uppercase());
        values.push(format!("{published}-namespace"));
        values.push(published.replace('-', "_"));
    }
    values.extend(
        [
            "regional",
            "account-regional,global",
            "Global",
            "directory",
            "",
        ]
        .iter()
        .map(|value| (*value).to_string()),
    );
    // A derivation that lands back on a published value states a namespace S3 does serve, so
    // it is no row of this table.
    values.retain(|value| !BUCKET_NAMESPACE_VALUES.contains(&value.as_str()));

    for (index, value) in values.iter().enumerate() {
        let name = format!("namespace-code-row-{index}");
        let case = format!("the namespace header {value:?}");
        let refused = create_bucket(&router, &name, None, Some(value)).await;
        assert_eq!(
            refused.status,
            400,
            "case {case:?}: expected HTTP 400, got {} with body {:?}",
            refused.status,
            text(&refused)
        );
        assert_eq!(
            refused.error_code(),
            INVALID_NAMESPACE_HEADER_CODE,
            "case {case:?}: expected the error code {INVALID_NAMESPACE_HEADER_CODE:?}, got \
             {:?} with body {:?}",
            refused.error_code(),
            text(&refused)
        );
        assert_eq!(
            refused.error_message(),
            invalid_namespace_header_message(value),
            "case {case:?}: expected the sentence {:?}, got {:?}",
            invalid_namespace_header_message(value),
            refused.error_message()
        );
        // The sentence names every namespace a create may ask for, so a caller reading it is
        // told what to send instead.
        for published in BUCKET_NAMESPACE_VALUES {
            assert!(
                refused.error_message().contains(published),
                "case {case:?}: the sentence must name {published:?}, got {:?}",
                refused.error_message()
            );
        }
        // And nothing came into being for it: the name the refused create asked for is still
        // free.
        let head = head_bucket(&router, &name).await;
        assert_eq!(
            head.status, 404,
            "case {case:?}: a refused create must leave the name free, got {}",
            head.status
        );
    }
}

#[tokio::test]
async fn every_published_namespace_is_still_served() {
    let router = router();
    let caller = caller_account();

    // Each value the model publishes, with a name that value admits: the global namespace
    // takes any well-formed name, and the account-regional one takes the
    // `prefix-accountId-region-an` form of the caller's own account
    // (`CreateBucketRequest$BucketNamespace`).
    for published in BUCKET_NAMESPACE_VALUES {
        let name = match *published {
            "account-regional" => format!("namespace-served-{caller}-us-east-1-an"),
            _ => format!("namespace-served-{published}"),
        };
        let created = create_bucket(&router, &name, None, Some(published)).await;
        assert_eq!(
            created.status,
            200,
            "case {published:?}: the published namespace must be served, got {} with body {:?}",
            created.status,
            text(&created)
        );
        let head = head_bucket(&router, &name).await;
        assert_eq!(
            head.status, 200,
            "case {published:?}: the created bucket must read back, got {}",
            head.status
        );
    }
}

/// `POST /<bucket>?delete` — `DeleteObjects`, with the `Delete` container as the payload.
async fn delete_objects(router: &MultiServiceRouter, name: &str, entries: &str) -> Answer {
    let body = format!("<Delete xmlns=\"{XMLNS}\">{entries}</Delete>");
    send(router, "POST", &format!("/{name}?delete"), &[], &body).await
}

/// The `(key, code, message)` triples a batch delete reported as per-entry failures.
fn entry_errors(answer: &Answer) -> Vec<(String, String, String)> {
    let body = text(answer);
    elements_of(&body, "Error")
        .iter()
        .map(|entry| {
            let one = |element: &str| {
                elements_of(entry, element)
                    .first()
                    .cloned()
                    .unwrap_or_default()
            };
            (one("Key"), one("Code"), one("Message"))
        })
        .collect()
}

/// The keys a batch delete confirmed.
fn deleted_keys(answer: &Answer) -> Vec<String> {
    elements_of(&text(answer), "Deleted")
        .iter()
        .filter_map(|entry| elements_of(entry, "Key").first().cloned())
        .collect()
}

/// What one identifier of a batch states about the object it addresses.
#[derive(Clone, Copy, Debug)]
enum Condition {
    /// No condition at all: the identifier deletes whatever is there.
    Unconditional,
    /// The object's OWN entity tag, which holds.
    OwnEtag,
    /// An entity tag of the right shape that is no object's, which does not hold.
    ForeignEtag,
    /// The entity tag of ANOTHER key of the same bucket, which does not hold for this one.
    OtherKeysEtag(&'static str),
}

impl Condition {
    /// Whether the condition this identifier carries HOLDS for the object it addresses —
    /// which is what decides whether that key is deleted or reported as a failed
    /// precondition. An identifier carrying no condition at all deletes whatever is there.
    fn holds(self) -> bool {
        matches!(self, Self::Unconditional | Self::OwnEtag)
    }
}

/// The three keys every row of the batch table writes, each with a payload of its own so
/// their entity tags differ.
const BATCH_KEYS: [&str; 3] = ["batch/first.txt", "batch/second.txt", "batch/third.txt"];

/// The payload of `key`: distinct per key, so no two of them share an entity tag.
fn payload_of(key: &str) -> Vec<u8> {
    format!("payload for {key}").into_bytes()
}

/// An entity tag of the shape S3 reports that no object of these fixtures carries.
const FOREIGN_ETAG: &str = "\"deadbeefdeadbeefdeadbeefdeadbeef\"";

#[tokio::test]
async fn a_batch_entry_whose_entity_tag_does_not_hold_is_a_precondition_failure() {
    let router = router();

    // The rows differ along WHICH identifiers carry a condition, how many of them do, where
    // they sit in the batch, and what the tag they carry compares to: the object's own tag,
    // a tag of the right shape that is nobody's, and the tag of another key of the same
    // bucket. What decides each identifier's outcome is whether its tag HOLDS for the object
    // it addresses, and nothing else about the batch.
    let rows: [(&str, [Condition; 3]); 6] = [
        (
            "one mismatch after a match",
            [
                Condition::OwnEtag,
                Condition::ForeignEtag,
                Condition::Unconditional,
            ],
        ),
        (
            "the mismatch first",
            [
                Condition::ForeignEtag,
                Condition::OwnEtag,
                Condition::Unconditional,
            ],
        ),
        (
            "two mismatches beside one unconditional delete",
            [
                Condition::ForeignEtag,
                Condition::ForeignEtag,
                Condition::Unconditional,
            ],
        ),
        (
            "a tag that belongs to another key of the same bucket",
            [
                Condition::OtherKeysEtag(BATCH_KEYS[1]),
                Condition::OwnEtag,
                Condition::Unconditional,
            ],
        ),
        (
            "every identifier mismatching",
            [
                Condition::ForeignEtag,
                Condition::OtherKeysEtag(BATCH_KEYS[0]),
                Condition::ForeignEtag,
            ],
        ),
        (
            "every identifier's own tag, so the whole batch is carried out",
            [
                Condition::OwnEtag,
                Condition::OwnEtag,
                Condition::OwnEtag,
            ],
        ),
    ];

    for (index, (case, conditions)) in rows.iter().enumerate() {
        // A bucket of its own per row, so what one row deleted cannot change the next.
        let name = format!("batch-entry-code-row-{index}");
        bucket(&router, &name).await;
        let mut etags: Vec<String> = Vec::new();
        for key in BATCH_KEYS {
            let stored = put_object(&router, &name, key, &payload_of(key), &[]).await;
            assert_eq!(
                stored.status,
                200,
                "case {case:?}: the fixture write of {key:?} must succeed, got {} with body \
                 {:?}",
                stored.status,
                text(&stored)
            );
            etags.push(
                stored
                    .header("etag")
                    .expect("a stored object reports its entity tag"),
            );
        }
        let etag_of = |key: &str| {
            let at = BATCH_KEYS
                .iter()
                .position(|held| *held == key)
                .expect("the table names a key of this bucket");
            etags[at].clone()
        };

        let entries: String = BATCH_KEYS
            .iter()
            .zip(conditions.iter())
            .map(|(key, condition)| {
                let element = match condition {
                    Condition::Unconditional => String::new(),
                    Condition::OwnEtag => format!("<ETag>{}</ETag>", etag_of(key)),
                    Condition::ForeignEtag => format!("<ETag>{FOREIGN_ETAG}</ETag>"),
                    Condition::OtherKeysEtag(other) => {
                        format!("<ETag>{}</ETag>", etag_of(other))
                    }
                };
                format!("<Object><Key>{key}</Key>{element}</Object>")
            })
            .collect();
        let answer = delete_objects(&router, &name, &entries).await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: the batch itself is served, got {} with body {:?}",
            answer.status,
            text(&answer)
        );

        // Each identifier whose entity tag did NOT hold is its own entry, under the code this
        // kind of bucket publishes for a failed precondition and that refusal's own sentence;
        // the identifiers whose condition held — and those that carried none — are carried out
        // in the same batch.
        let expected: Vec<(String, String, String)> = BATCH_KEYS
            .iter()
            .zip(conditions.iter())
            .filter(|(_, condition)| !condition.holds())
            .map(|(key, _)| {
                (
                    (*key).to_string(),
                    batch_delete_precondition_code(false).to_string(),
                    PRECONDITION_FAILED_MESSAGE.to_string(),
                )
            })
            .collect();
        assert_eq!(
            entry_errors(&answer),
            expected,
            "case {case:?}: expected the entries {expected:?}, got {:?} in body {:?}",
            entry_errors(&answer),
            text(&answer)
        );
        // On a general purpose bucket the entry carries an error CODE: no entry reports a
        // status line, so a client dispatching on the code never reads one.
        for (key, code, _) in entry_errors(&answer) {
            assert!(
                !code.chars().next().is_some_and(char::is_numeric) && !code.contains(' '),
                "case {case:?}: the code for {key:?} must identify an error condition rather \
                 than state an HTTP status line, got {code:?}"
            );
        }

        // The identifiers whose condition held were carried out in the same batch, and every
        // identifier whose tag did not hold left its object stored with the entity tag it was
        // written under.
        let confirmed = deleted_keys(&answer);
        for (key, condition) in BATCH_KEYS.iter().zip(conditions.iter()) {
            let read = get_object(&router, &name, key, "", &[]).await;
            if condition.holds() {
                assert!(
                    confirmed.contains(&(*key).to_string()),
                    "case {case:?}: {key:?} must be confirmed deleted, got {confirmed:?}"
                );
                assert_eq!(
                    read.status,
                    404,
                    "case {case:?}: {key:?} must be gone, got {} with body {:?}",
                    read.status,
                    text(&read)
                );
            } else {
                assert!(
                    !confirmed.contains(&(*key).to_string()),
                    "case {case:?}: {key:?} must not be reported deleted, got {confirmed:?}"
                );
                assert_eq!(
                    read.status,
                    200,
                    "case {case:?}: {key:?} must survive, got {} with body {:?}",
                    read.status,
                    text(&read)
                );
                assert_eq!(
                    read.header("etag"),
                    Some(etag_of(key)),
                    "case {case:?}: {key:?} must keep the entity tag it was written under, \
                     got {:?}",
                    read.header("etag")
                );
            }
        }
    }
}
