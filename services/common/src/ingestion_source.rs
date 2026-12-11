// SPDX-License-Identifier: CC0-1.0

//! The Amazon S3 SOURCE an ingestion reads, stated once: which objects a source holds, what
//! one of those objects holds, and which objects an Amazon S3 event notification names.
//!
//! More than one service of this emulator ingests Amazon S3 objects into a search index —
//! OpenSearch Serverless ingests into a collection's index, OpenSearch Service into a
//! domain's — and the parts below are the ones that are the same wherever the documents end
//! up: the bucket an ARN or a name addresses, the keys a listing answers, the documents one
//! object's bytes hold and the ids they are indexed under, the record a failure is written
//! as, and the objects a notification names. They live here so the services that ingest
//! cannot disagree about any of them; what each service keeps is where the documents go and
//! how its own API reports the ingestion.
//!
//! The source is reached the way any emulated service reaches another — the AWS SDK over the
//! emulator's in-process transport, through the operation callback
//! ([`smithy_server_runtime::OperationContext::callback`]), which opens no socket, resolves
//! no name and reaches nothing outside this process — so the objects a caller staged with
//! `PutObject` are the objects an ingestion lists, and the notifications a caller sent with
//! `SendMessage` are the ones it takes in.
//!
//! Everything here is BOUNDED, because what it reads is caller-written: at most
//! [`MAX_OBJECTS_PER_ROUND`] keys come out of one listing or one notification body, at most
//! [`MAX_OBJECT_BYTES`] of one object are buffered, and the documents one object yields are
//! bounded by how many fit in that.

use ::smithy_server_runtime::EmbeddedEmulator;

use crate::s3_object_read::{answered_refusal, ObjectRead};

/// The most objects one ingestion round lists from one source.
///
/// EMULATOR RESOURCE GUARD, not an AWS limit: every object listed is read into memory and
/// indexed into a store this process holds, so a round is bounded rather than sized by
/// however many objects a bucket happens to hold. With [`MAX_OBJECT_BYTES`] it is also what
/// bounds the memory one round can hold at once (the two multiplied), which is why neither
/// is generous.
pub const MAX_OBJECTS_PER_ROUND: i32 = 100;

/// The most bytes of ONE object an ingestion buffers. An object past it is accounted for as
/// failed rather than read, exactly as [`crate::s3_object_read::read_object`] reports it.
pub const MAX_OBJECT_BYTES: usize = 256 * 1024;

/// How many objects one ingestion holds in memory at once: a round reads its keys in chunks
/// of this size and writes each chunk into the destination before reading the next, so the
/// memory one round holds is bounded by this many objects of [`MAX_OBJECT_BYTES`] rather
/// than by however many keys the round was handed.
pub const INGEST_CHUNK: usize = 10;

/// The most notifications one drain of a stream's queue takes in: Amazon SQS's own
/// `ReceiveMessage` maximum, so one call takes a whole batch.
pub const MAX_NOTIFICATIONS_PER_ROUND: i32 = 10;

/// The member of an Amazon S3 event notification holding one record per object event — the
/// shape Amazon S3 documents for the notification it delivers to a queue.
const NOTIFICATION_RECORDS: &str = "Records";

/// One Amazon S3 source an ingestion reads: the bucket, the account that owns it, and the
/// key prefix that narrows the listing.
#[derive(Debug, Clone, Default)]
pub struct Source {
    /// The bucket's name or ARN, as the ingestion's own source member carries it.
    pub bucket: String,
    /// The account the bucket is expected to belong to, where the source names one.
    pub owner: Option<String>,
    /// The key prefix the listing is narrowed by, where the source names one.
    pub key_prefix: Option<String>,
}

/// What the object store ANSWERED about a source nothing can be read from — each service
/// words its own failure code for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceRefusal {
    /// The store answered that it holds no such bucket.
    NotFound,
    /// The store answered that reading the source is not permitted.
    AccessDenied,
}

/// What one source listing answered: the keys it holds, or why no object can be read from
/// it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceListing {
    /// The object store answered the listing, and these are the keys under the source.
    Keys(Vec<String>),
    /// The object store ANSWERED that the source is not there, or that reading it is not
    /// permitted.
    Refused(SourceRefusal),
    /// Nothing answered the listing, so nothing is known about the source.
    Unanswered,
}

/// The bucket NAME `value` addresses.
///
/// An ingestion source's bucket member is "the name or Amazon Resource Name (ARN) of the
/// Amazon S3 bucket", and Amazon S3's own operations take the name, so an ARN is read down
/// to the bucket it names (`arn:<partition>:s3:::<bucket>`).
#[must_use]
pub fn bucket_name(value: &str) -> String {
    match value.rsplit_once(':') {
        Some((prefix, bucket)) if prefix.starts_with("arn:") => bucket.to_string(),
        _ => value.to_string(),
    }
}

/// The keys the source `source` holds, as the object store answers them.
///
/// A key ending in `/` is the folder marker a console creates, which holds no document to
/// ingest, and an empty bucket member names no bucket anywhere — so neither reaches the
/// store. The listing is clamped to [`MAX_OBJECTS_PER_ROUND`] by the store itself.
pub async fn list_source_keys(
    callback: &EmbeddedEmulator,
    region: &str,
    source: &Source,
) -> SourceListing {
    if source.bucket.trim().is_empty() {
        return SourceListing::Refused(SourceRefusal::NotFound);
    }
    // Built by the shared constructor, so this hop is configured exactly as every other
    // emulated service's hop into the object store is.
    let client = crate::s3_client::s3_client(callback, region);
    let mut listing = client
        .list_objects_v2()
        .bucket(bucket_name(&source.bucket))
        .max_keys(MAX_OBJECTS_PER_ROUND);
    if let Some(prefix) = source.key_prefix.as_deref().filter(|p| !p.is_empty()) {
        listing = listing.prefix(prefix);
    }
    if let Some(owner) = source.owner.as_deref().filter(|owner| !owner.is_empty()) {
        listing = listing.expected_bucket_owner(owner);
    }
    match listing.send().await {
        Ok(answered) => SourceListing::Keys(
            answered
                .contents()
                .iter()
                .filter_map(|object| object.key())
                .filter(|key| !key.is_empty() && !key.ends_with('/'))
                .map(str::to_string)
                .collect(),
        ),
        Err(error) => match answered_refusal(&error) {
            ObjectRead::Absent => SourceListing::Refused(SourceRefusal::NotFound),
            ObjectRead::Denied => SourceListing::Refused(SourceRefusal::AccessDenied),
            ObjectRead::Served(_) | ObjectRead::Unreadable | ObjectRead::Unanswered => {
                SourceListing::Unanswered
            }
        },
    }
}

/// The documents one ingested object holds, under the ids they are indexed by, or `None`
/// when its bytes hold no JSON document an index takes.
///
/// A bulk source object holds either ONE JSON document or a SEQUENCE of them, one per line —
/// the newline-delimited JSON a bulk source is written in — so both are read here, by the
/// maintained JSON parser this workspace already reads documents with.
///
/// The ids: an object holding one document is indexed under the object's OWN key, so a
/// reader addresses the document by the key it came from; one holding several indexes its
/// n-th document under `<key>:<n>`, counted from 1, so the documents of one object neither
/// collide with each other nor with another object's and each id still names where it came
/// from.
///
/// BOUNDED by [`MAX_OBJECT_BYTES`], the most bytes of one object an ingestion buffers at
/// all: how many documents one object yields is bounded by how many lines fit in that.
#[must_use]
pub fn source_documents(key: &str, bytes: &[u8]) -> Option<Vec<(String, ::serde_json::Value)>> {
    // One document is read whole rather than by lines, so a source written across several
    // lines is the one document it is.
    if let Ok(value) = ::serde_json::from_slice::<::serde_json::Value>(bytes) {
        // A document is an OBJECT of fields: a bare scalar or array is not one an index maps.
        if !value.is_object() {
            return None;
        }
        return Some(vec![(key.to_string(), value)]);
    }

    let text = ::std::str::from_utf8(bytes).ok()?;
    let mut documents: Vec<(String, ::serde_json::Value)> = Vec::new();
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let value: ::serde_json::Value = ::serde_json::from_str(line).ok()?;
        if !value.is_object() {
            return None;
        }
        let position = documents.len().saturating_add(1);
        documents.push((format!("{key}:{position}"), value));
    }
    (!documents.is_empty()).then_some(documents)
}

/// What a failure index records for one object that could not be ingested: where it came
/// from and why the destination would not take it.
#[must_use]
pub fn failure_record(bucket: &str, key: &str, reason: &str) -> ::serde_json::Value {
    ::serde_json::json!({
        "bucket": bucket,
        "objectKey": key,
        "reason": reason,
    })
}

/// The objects one Amazon S3 event notification names, grouped by the bucket they are in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotifiedBucket {
    /// The bucket the notification named.
    pub bucket: String,
    /// The keys it named in that bucket, each ONCE: a body naming one key twice names one
    /// object, so it is read once.
    pub keys: Vec<String>,
}

/// The objects one Amazon S3 event notification names, by bucket.
///
/// Amazon S3 delivers a notification as a JSON document whose `Records` each carry
/// `s3.bucket.name` and `s3.object.key`, with the key URL-encoded — so the key is decoded
/// through the framework's own decoder rather than read as given.
///
/// The body is written by whoever SENT the message, so what is read out of it is bounded
/// here as well as at the call site: a key is kept only once per bucket, and at most
/// [`MAX_OBJECTS_PER_ROUND`] keys are taken from one body, whatever its `Records` holds.
#[must_use]
pub fn notified_objects(body: &str) -> Vec<NotifiedBucket> {
    let Ok(::serde_json::Value::Object(document)) = ::serde_json::from_str(body) else {
        return Vec::new();
    };
    let bound = usize::try_from(MAX_OBJECTS_PER_ROUND).unwrap_or_default();
    let mut named: Vec<NotifiedBucket> = Vec::new();
    let mut taken = 0usize;
    for record in document
        .get(NOTIFICATION_RECORDS)
        .and_then(::serde_json::Value::as_array)
        .into_iter()
        .flatten()
    {
        if taken >= bound {
            break;
        }
        let bucket = record
            .pointer("/s3/bucket/name")
            .and_then(::serde_json::Value::as_str)
            .unwrap_or_default();
        let key = record
            .pointer("/s3/object/key")
            .and_then(::serde_json::Value::as_str)
            .unwrap_or_default();
        if bucket.is_empty() || key.is_empty() {
            continue;
        }
        let key = notified_key(key);
        match named.iter_mut().find(|held| held.bucket == bucket) {
            Some(held) => {
                if held.keys.contains(&key) {
                    continue;
                }
                held.keys.push(key);
            }
            None => named.push(NotifiedBucket {
                bucket: bucket.to_string(),
                keys: vec![key],
            }),
        }
        taken += 1;
    }
    named
}

/// The object key a notification names, decoded: Amazon S3 URL-encodes the key in the
/// notification it delivers, writing a space as `+`.
fn notified_key(key: &str) -> String {
    ::smithy_server_runtime::percent_decode(&key.replace('+', " "))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a source's bucket member is read down to the bucket NAME it addresses, whether
    /// it carries the name itself or the ARN of the bucket.
    #[test]
    fn a_source_bucket_is_read_down_to_the_name_it_addresses() {
        let rows: &[(&str, &str, &str)] = &[
            ("a plain name", "documents", "documents"),
            (
                "the bucket's ARN",
                "arn:aws:s3:::documents",
                "documents",
            ),
            (
                "an ARN of another partition",
                "arn:aws-us-gov:s3:::documents",
                "documents",
            ),
            (
                "a name carrying dots and dashes",
                "my.documents-2026",
                "my.documents-2026",
            ),
            // Not an ARN at all: nothing is read off a value that does not begin one.
            ("a name carrying a colon", "odd:name", "odd:name"),
        ];
        for (case, value, expected) in rows {
            let actual = bucket_name(value);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// One row of the document rule: the case, the object's bytes, and the documents it
    /// holds as `(id, rendered JSON)` — or none at all.
    type DocumentRow<'a> = (&'a str, &'a [u8], Option<Vec<(&'a str, &'a str)>>);

    /// RULE: one source object holds either ONE JSON document, indexed under the object's own
    /// key, or newline-delimited JSON documents, each indexed under `<key>:<n>` counted from
    /// 1; bytes that hold no JSON object hold no document at all.
    #[test]
    fn a_source_object_holds_the_documents_its_bytes_spell() {
        let rows: &[DocumentRow<'_>] = &[
            (
                "one document",
                br#"{"title":"one"}"#,
                Some(vec![("orders.json", r#"{"title":"one"}"#)]),
            ),
            (
                "one document written across several lines",
                b"{\n  \"title\": \"one\"\n}",
                Some(vec![("orders.json", r#"{"title":"one"}"#)]),
            ),
            (
                "two newline-delimited documents",
                b"{\"title\":\"one\"}\n{\"title\":\"two\"}\n",
                Some(vec![
                    ("orders.json:1", r#"{"title":"one"}"#),
                    ("orders.json:2", r#"{"title":"two"}"#),
                ]),
            ),
            (
                "newline-delimited documents with a blank line between them",
                b"{\"title\":\"one\"}\n\n{\"title\":\"two\"}",
                Some(vec![
                    ("orders.json:1", r#"{"title":"one"}"#),
                    ("orders.json:2", r#"{"title":"two"}"#),
                ]),
            ),
            // A bare array, a bare scalar and bytes that are no JSON at all are not
            // documents an index maps.
            ("an array of documents", br#"[{"title":"one"}]"#, None),
            ("a bare scalar", b"42", None),
            ("text that is not JSON", b"not a document", None),
            ("no bytes at all", b"", None),
            (
                "a line that is not a JSON object",
                b"{\"title\":\"one\"}\n7\n",
                None,
            ),
        ];
        for (case, bytes, expected) in rows {
            let actual = source_documents("orders.json", bytes);
            let rendered: Option<Vec<(String, String)>> = actual.as_ref().map(|documents| {
                documents
                    .iter()
                    .map(|(id, value)| (id.clone(), value.to_string()))
                    .collect()
            });
            let wanted: Option<Vec<(String, String)>> = expected.as_ref().map(|documents| {
                documents
                    .iter()
                    .map(|(id, value)| ((*id).to_string(), (*value).to_string()))
                    .collect()
            });
            assert_eq!(
                rendered, wanted,
                "case {case:?}: expected {wanted:?}, got {rendered:?}"
            );
        }
    }

    /// RULE: the objects a notification names are the `Records` it carries, by bucket, with
    /// each key decoded and kept once; a body that is no notification names none.
    #[test]
    fn a_notification_names_the_objects_its_records_carry() {
        let one = ::serde_json::json!({
            "Records": [
                { "s3": { "bucket": { "name": "staged" }, "object": { "key": "a+b.json" } } },
                { "s3": { "bucket": { "name": "staged" }, "object": { "key": "a+b.json" } } },
                { "s3": { "bucket": { "name": "staged" }, "object": { "key": "nested%2Fc.json" } } },
                { "s3": { "bucket": { "name": "other" }, "object": { "key": "d.json" } } },
                { "s3": { "bucket": { "name": "" }, "object": { "key": "e.json" } } },
                { "s3": { "object": { "key": "f.json" } } },
            ],
        })
        .to_string();
        let named = notified_objects(&one);
        assert_eq!(
            named,
            vec![
                NotifiedBucket {
                    bucket: "staged".to_string(),
                    keys: vec!["a b.json".to_string(), "nested/c.json".to_string()],
                },
                NotifiedBucket {
                    bucket: "other".to_string(),
                    keys: vec!["d.json".to_string()],
                },
            ],
            "case a notification naming several objects: expected the decoded keys once \
             each, by bucket, got {named:?}"
        );

        for (case, body) in [
            ("a body that is not JSON", "not a notification"),
            ("a body carrying no records", r#"{"Records":[]}"#),
            ("a body that is a JSON array", r#"[{"s3":{}}]"#),
            ("the test event a destination is validated with", r#"{"Service":"Amazon S3"}"#),
        ] {
            let named = notified_objects(body);
            assert!(
                named.is_empty(),
                "case {case:?}: expected no object named, got {named:?}"
            );
        }
    }
}
