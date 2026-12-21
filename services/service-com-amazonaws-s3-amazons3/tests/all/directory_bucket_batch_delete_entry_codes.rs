// SPDX-License-Identifier: CC0-1.0

//! The `<Code>` one identifier's FAILED conditional delete carries in a batch `DeleteObjects`
//! answer.
//!
//! The rule under test: a `DeleteObjects` identifier whose conditional members do not hold
//! for the object it addresses fails that key alone, and the entry reporting it carries the
//! token the ADDRESSED BUCKET KIND publishes for a failed precondition — a directory bucket
//! the HTTP status line of the refusal — beside the one sentence that refusal publishes, while
//! the identifiers whose conditions hold are deleted in the same call. `Error$Code` is "a
//! string that uniquely identifies an error condition … meant to be read and understood by
//! programs that detect and handle errors by type"
//! (`smithy_query(query="doc",shape="Error",member="Code")`), free-form, which is why a bucket
//! kind may identify one condition by a token of its own.
//!
//! Which conditional members a bucket kind serves is per MEMBER:
//! `ObjectIdentifier$LastModifiedTime` and `$Size` state "this functionality is only supported
//! for directory buckets", so an identifier of a batch addressed to a GENERAL PURPOSE bucket
//! that carries one of them is that key's `NotImplemented` failure there, while `$ETag` states
//! no such restriction — its own note is about what the tags of S3 Express One Zone look like
//! — and is judged by both kinds of bucket. The rows below drive both halves.
//!
//! The rows differ along what the rule generalises over: the kind of bucket the batch
//! addresses, WHICH conditional member fails (`ETag`, `LastModifiedTime` in either of the two
//! spellings a client writes an instant in, and `Size`), HOW its value misses the stored
//! object's (short, over, zero, a tag that is nobody's, the tag of another key of the same
//! bucket), whether a condition that HOLDS is carried beside the failing one, and where the
//! failing identifier sits among the siblings of the batch.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the
//! wire behaviour: status, the entry's code and message, which keys the batch confirmed, and
//! what the guarded key holds afterwards.

use service_com_amazonaws_s3_amazons3::state::{
    batch_delete_precondition_code, NOT_IMPLEMENTED_CODE, NOT_IMPLEMENTED_FORM_FIELD_MESSAGE,
    PRECONDITION_FAILED_MESSAGE, PRECONDITION_FAILED_STATUS, PRECONDITION_FAILED_STATUS_LINE,
};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{elements_of, router, send, Answer};
use super::directory_bucket_sessions_and_appends::directory_bucket;
use super::object_and_tagging_roundtrip::{bucket, get_object, put_object, text};

/// The XML namespace botocore puts on an S3 request payload.
const XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The key every row guards with a condition that does not hold.
const GUARDED: &str = "batch/guarded.bin";
/// The key every row deletes under a condition that DOES hold, beside the guarded one.
const MATCHED: &str = "batch/matched.csv";
/// The key every row deletes with no condition at all.
const PLAIN: &str = "batch/plain.txt";

/// The three keys of every row, in the order they are written.
const BATCH_KEYS: [&str; 3] = [GUARDED, MATCHED, PLAIN];

/// The payload of `key`: distinct per key, so no two objects of a row share an entity tag.
fn payload_of(key: &str) -> Vec<u8> {
    format!("payload for {key}").into_bytes()
}

/// An entity tag of the shape S3 reports that no object of these fixtures carries.
const FOREIGN_ETAG: &str = "\"deadbeefdeadbeefdeadbeefdeadbeef\"";

/// An instant no object of this suite was written at — the clock is read at the write, so a
/// time in the past matches none of them — in the HTTP-date form the member declares
/// (`ObjectIdentifier$LastModifiedTime` is `http-date`).
const ANOTHER_TIME_HTTP_DATE: &str = "Thu, 01 Jan 2015 00:00:00 GMT";
/// The same instant in the ISO 8601 spelling an SDK that ignores that trait writes.
const ANOTHER_TIME_ISO: &str = "2015-01-01T00:00:00Z";

/// Which kind of bucket a row addresses its batch to.
#[derive(Clone, Copy, Debug)]
enum Kind {
    /// A general purpose bucket, which judges the `ETag` condition and serves neither of the
    /// two members documented for directory buckets alone.
    GeneralPurpose,
    /// A directory bucket, which judges `LastModifiedTime` and `Size` as well.
    Directory,
}

/// HOW the guarded identifier's condition misses the object it addresses.
#[derive(Clone, Copy, Debug)]
enum Guard {
    /// An entity tag of the right shape that is no object's.
    ForeignEtag,
    /// The entity tag of another key of the same bucket.
    OtherKeysEtag,
    /// A size one byte short of the object's length.
    SizeShort,
    /// A size one byte over it.
    SizeOver,
    /// No bytes at all, for an object that holds some.
    SizeZero,
    /// A modification time that is no object's, in the HTTP-date form the member declares.
    TimeHttpDate,
    /// The same, in the ISO 8601 spelling.
    TimeIso,
    /// A size that is one byte short BESIDE the object's own modification time, which holds:
    /// every member the identifier carries has to hold, so the one that does not refuses the
    /// delete.
    SizeShortBesideItsOwnTime,
}

impl Guard {
    /// Whether this guard states a condition through a member S3 documents for DIRECTORY
    /// buckets alone (`ObjectIdentifier$LastModifiedTime`, `$Size`) rather than through the
    /// entity tag every kind of bucket judges — which is what decides whether a general
    /// purpose bucket judges the condition or answers that the field implies functionality it
    /// does not implement.
    fn through_a_directory_bucket_member(self) -> bool {
        !matches!(self, Self::ForeignEtag | Self::OtherKeysEtag)
    }
}

/// What the guarded identifier of a row states about the object it addresses: the conditional
/// elements, built from what the bucket really holds.
fn guard_elements(guard: Guard, held: &Held) -> String {
    let size = |bytes: i64| format!("<Size>{bytes}</Size>");
    let time = |value: &str| format!("<LastModifiedTime>{value}</LastModifiedTime>");
    let length = i64::try_from(held.length).expect("a fixture payload fits an i64");
    match guard {
        Guard::ForeignEtag => format!("<ETag>{FOREIGN_ETAG}</ETag>"),
        Guard::OtherKeysEtag => format!("<ETag>{}</ETag>", held.other_etag),
        Guard::SizeShort => size(length - 1),
        Guard::SizeOver => size(length + 1),
        Guard::SizeZero => size(0),
        Guard::TimeHttpDate => time(ANOTHER_TIME_HTTP_DATE),
        Guard::TimeIso => time(ANOTHER_TIME_ISO),
        Guard::SizeShortBesideItsOwnTime => {
            format!("{}{}", time(&held.last_modified), size(length - 1))
        }
    }
}

/// What the guarded object of a row really holds, which the conditions are built from.
struct Held {
    /// The guarded object's own entity tag.
    etag: String,
    /// The entity tag of ANOTHER key of the same bucket.
    other_etag: String,
    /// The guarded object's own modification time, as a read reports it (an HTTP date).
    last_modified: String,
    /// The guarded object's length in bytes.
    length: usize,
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

#[tokio::test]
async fn a_batch_entry_reports_a_failed_precondition_under_the_bucket_kinds_own_token() {
    let router = router();

    // The published tokens: the status line is the status that refusal is rendered with
    // followed by its reason phrase, rather than a second spelling of a number.
    assert!(
        PRECONDITION_FAILED_STATUS_LINE.starts_with(&PRECONDITION_FAILED_STATUS.to_string()),
        "the status-line token must state the status {PRECONDITION_FAILED_STATUS} it is the \
         line of, got {PRECONDITION_FAILED_STATUS_LINE:?}"
    );

    let rows: [(Kind, Guard); 12] = [
        // A general purpose bucket judges the entity tag, so these are the two ways such a
        // condition can fail there...
        (Kind::GeneralPurpose, Guard::ForeignEtag),
        (Kind::GeneralPurpose, Guard::OtherKeysEtag),
        // ...and the two members it does not serve at all are that key's own
        // `NotImplemented` there, whatever their values would have compared to.
        (Kind::GeneralPurpose, Guard::SizeShort),
        (Kind::GeneralPurpose, Guard::TimeHttpDate),
        // A directory bucket judges all three members.
        (Kind::Directory, Guard::ForeignEtag),
        (Kind::Directory, Guard::OtherKeysEtag),
        (Kind::Directory, Guard::SizeShort),
        (Kind::Directory, Guard::SizeOver),
        (Kind::Directory, Guard::SizeZero),
        (Kind::Directory, Guard::TimeHttpDate),
        (Kind::Directory, Guard::TimeIso),
        (Kind::Directory, Guard::SizeShortBesideItsOwnTime),
    ];

    for (index, (kind, guard)) in rows.iter().enumerate() {
        let case = format!("{guard:?} on a {kind:?} bucket");
        // A bucket of its own per row, so what one row deleted cannot change the next.
        let name = match kind {
            Kind::GeneralPurpose => format!("batch-entry-code-{index}"),
            Kind::Directory => format!("batch-entry-code-{index}--use1-az4--x-s3"),
        };
        match kind {
            Kind::GeneralPurpose => bucket(&router, &name).await,
            Kind::Directory => directory_bucket(&router, &name, "use1-az4").await,
        }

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
        let read = get_object(&router, &name, GUARDED, "", &[]).await;
        assert_eq!(
            read.status,
            200,
            "case {case:?}: the guarded fixture must read back, got {} with body {:?}",
            read.status,
            text(&read)
        );
        let held = Held {
            etag: etags[0].clone(),
            other_etag: etags[1].clone(),
            last_modified: read
                .header("last-modified")
                .expect("a read reports the object's modification time"),
            length: payload_of(GUARDED).len(),
        };

        // The batch: the guarded identifier, one whose own entity tag HOLDS, and one carrying
        // no condition at all — with the guarded one rotated through the three positions, so
        // where it sits cannot be what decides the answer.
        let mut identifiers: [String; 3] = [
            format!(
                "<Object><Key>{GUARDED}</Key>{}</Object>",
                guard_elements(*guard, &held)
            ),
            format!(
                "<Object><Key>{MATCHED}</Key><ETag>{}</ETag></Object>",
                etags[1]
            ),
            format!("<Object><Key>{PLAIN}</Key></Object>"),
        ];
        let positions = identifiers.len();
        identifiers.rotate_right(index % positions);
        let answer = delete_objects(&router, &name, &identifiers.concat()).await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: the batch itself is served, got {} with body {:?}",
            answer.status,
            text(&answer)
        );

        // The identifier that FAILED is the entry, and it is the guarded one alone: the
        // identifier whose own entity tag HOLDS is judged by both kinds of bucket and carried
        // out, as is the one that carries no condition. WHAT the guarded entry reports is the
        // bucket kind's own token for a failed precondition where the condition was JUDGED,
        // and `NotImplemented` where the general purpose bucket does not serve the member the
        // condition was stated through.
        let expected: Vec<(String, String, String)> = vec![match (kind, guard) {
            (Kind::GeneralPurpose, guard) if guard.through_a_directory_bucket_member() => (
                GUARDED.to_string(),
                NOT_IMPLEMENTED_CODE.to_string(),
                NOT_IMPLEMENTED_FORM_FIELD_MESSAGE.to_string(),
            ),
            (kind, _) => (
                GUARDED.to_string(),
                batch_delete_precondition_code(matches!(kind, Kind::Directory)).to_string(),
                PRECONDITION_FAILED_MESSAGE.to_string(),
            ),
        }];
        assert_eq!(
            entry_errors(&answer),
            expected,
            "case {case:?}: expected the entries {expected:?}, got {:?} in body {:?}",
            entry_errors(&answer),
            text(&answer)
        );

        // The identifiers that were carried out were carried out in the same call, and the
        // guarded key is still there with the bytes and the entity tag it was written under: a
        // refused identifier takes nothing away.
        let confirmed = deleted_keys(&answer);
        let carried_out: &[&str] = &[MATCHED, PLAIN];
        for key in carried_out {
            assert!(
                confirmed.contains(&key.to_string()),
                "case {case:?}: {key:?} must be confirmed deleted, got {confirmed:?}"
            );
            let after = get_object(&router, &name, key, "", &[]).await;
            assert_eq!(
                after.status,
                404,
                "case {case:?}: {key:?} must be gone, got {} with body {:?}",
                after.status,
                text(&after)
            );
        }
        assert!(
            !confirmed.contains(&GUARDED.to_string()),
            "case {case:?}: {GUARDED:?} must not be reported deleted, got {confirmed:?}"
        );
        let after = get_object(&router, &name, GUARDED, "", &[]).await;
        assert_eq!(
            after.status,
            200,
            "case {case:?}: {GUARDED:?} must survive, got {} with body {:?}",
            after.status,
            text(&after)
        );
        assert_eq!(
            after.header("etag"),
            Some(held.etag.clone()),
            "case {case:?}: {GUARDED:?} must keep the entity tag it was written under, got \
             {:?}",
            after.header("etag")
        );
        assert_eq!(
            after.body.as_ref(),
            payload_of(GUARDED).as_slice(),
            "case {case:?}: {GUARDED:?} must hold the bytes it was written with"
        );
    }
}
