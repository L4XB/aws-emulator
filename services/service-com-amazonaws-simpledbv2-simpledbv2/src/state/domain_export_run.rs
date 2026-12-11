// SPDX-License-Identifier: CC0-1.0

//! What a domain export RUNS: the objects it writes into the bucket its start named.
//!
//! `StartDomainExport` "initiates the export of a SimpleDB domain to an S3 bucket"
//! (`smithy_query(query="operation",operation="StartDomainExport")`), so the export IS the
//! write: the items the exported domain holds are serialized into data objects inside this
//! one export's key space under the `s3KeyPrefix` the request named
//! ([`super::StoredExport::export_key_prefix`]), beside a manifest file enumerating those
//! data objects and a manifest summary describing the export. A client LISTS the prefix it
//! asked for to find them, because they are objects this emulator's own Amazon S3 holds —
//! written through the in-process transport every emulated service reaches another over
//! ([`::service_common::s3_client`]), which opens no socket and reaches nothing outside
//! this process. The value `GetExport` publishes for `exportManifest` is a different
//! rendering of the summary's name and addresses none of these objects
//! ([`super::StoredExport::reported_manifest_key`]), which is why the listing is the way
//! in.
//!
//! The run is performed by the start itself, with the serialized items read off the domain
//! while the store is locked and the write made after the guard is dropped. What the run
//! leaves behind is a fact about the object store, so the status the clock then owes the
//! export is read off it: an export whose data was written reaches `SUCCEEDED`, and one the
//! object store refused reaches `FAILED` carrying that refusal
//! ([`super::StoredExport::settle`]).
//!
//! # The serialized form
//!
//! The repo carries no model for the export's file format, so the form here is the API's
//! OWN vocabulary and nothing invented beside it: one document carrying the exported items,
//! each naming the item and carrying one entry per attribute NAME with the values stored
//! under it — an attribute is multi-valued, so a name holds a set of values
//! ([`super::simpledb_domains`]). Beside it the export writes the two manifests of the
//! layout: the summary describing the export as a whole, and the manifest naming the data
//! objects it wrote.
//!
//! # The artifact set
//!
//! What ONE export leaves in the bucket is the whole set [`export_objects`] composes — the
//! marker that says its run began, its data files under their own names inside the data
//! segment, the two manifests, and one checksum object per manifest — and nothing else. The
//! set matters beyond the reading of it: a client that removes an export's artifacts removes
//! exactly the keys of this layout, and an object an export writes at a name outside it
//! survives that cleanup, so the bucket it was exported into can never be deleted ("All
//! objects … in the bucket must be deleted before the bucket itself can be deleted",
//! Amazon S3's `DeleteBucket`).

use ::aws_smithy_types::error::metadata::ProvideErrorMetadata;
use smithy_server_runtime::OperationContext;

use super::simpledb_domains::{Domain, ItemAttributes};
use super::StoredExport;

/// The media type the export's JSON documents are stored under — its data files and its
/// two manifests.
const JSON_MEDIA_TYPE: &str = "application/json";

/// The media type the export's NON-document artifacts are stored under: the marker object
/// that carries no body at all, and the checksum objects, which carry one line of text.
const TEXT_MEDIA_TYPE: &str = "text/plain";

/// The name of the marker object an export writes at the head of its own key space, BESIDE
/// the data segment, when its run begins.
///
/// It carries no body: what it says is that this export's run started writing into this key
/// space, which is what lets a client (and the cleanup that removes an export's artifacts)
/// find an export's space even before a manifest is in it.
const STARTED_MARKER_FILE: &str = "_started";

/// The fixed stem of every data file an export writes, inside the DATA key space of the
/// export ([`StoredExport::export_data_key_prefix`]) — the segment that separates what the
/// export carries from the manifests that describe it.
///
/// The name is completed by [`data_file_name`]: the stem, this file's own number among the
/// export's data files and the total number of them.
const DATA_FILE_STEM: &str = "dataFile";

/// The extension every JSON document of the layout carries, data files included.
const JSON_EXTENSION: &str = "json";

/// The extension of the CHECKSUM object that accompanies each of the export's manifests
/// ([`checksum_key`]), naming the digest its single line carries.
const CHECKSUM_EXTENSION: &str = "md5";

/// The version the manifest states for the form its data file is written in: the version
/// of the Amazon SimpleDB API whose items that file carries.
const EXPORT_FORMAT_VERSION: &str = crate::service::sdb_query_api::API_VERSION;

/// The `ServerSideEncryption` an `s3SseAlgorithm` of `KMS` asks Amazon S3 for, as S3's own
/// member spells it (the modelled values are `AES256` and `KMS`; S3's are `AES256` and
/// `aws:kms`).
const S3_SSE_KMS: &str = "aws:kms";

/// The modelled `s3SseAlgorithm` value that names AWS KMS.
const SSE_ALGORITHM_KMS: &str = "KMS";

/// One object an export writes: the key it is written to, the document it carries and the
/// media type it is stored under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportObject {
    pub key: String,
    pub body: String,
    /// What the object IS, as Amazon S3 stores and serves it: a JSON document, or the one
    /// line of text a checksum carries (and the empty marker).
    pub media_type: &'static str,
}

/// Why an export could not write its data: the Amazon S3 answer the write was refused
/// with, as the export's own `failureCode` and `failureMessage`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportFailure {
    pub code: String,
    pub message: String,
}

impl ExportFailure {
    /// The failure for a bucket the object store answered that it does not hold.
    fn no_such_bucket(bucket: &str) -> Self {
        Self {
            code: "NoSuchBucket".to_string(),
            message: Self::sentence(&format!(
                "the specified bucket {bucket} does not exist."
            )),
        }
    }

    /// The failure for a write the object store ANSWERED with a code of its own, outside
    /// the two families above: the store named that code ABOUT this write, so no object was
    /// stored at that address and the export carries the store's own answer.
    ///
    /// The code travels as the store named it, minus the characters the modelled
    /// `failureCode` does not admit (`@pattern("^[a-zA-Z0-9]+$")`, source:
    /// `smithy_query(query="shape",shape="FailureCode")`), which is what a qualified relay
    /// such as an error the object store raised inside another service carries; the store's
    /// own code and its own sentence travel verbatim in the message, which the model
    /// constrains only to be non-empty. A code holding nothing the member admits is
    /// reported as [`REFUSED_FAILURE_CODE`], the one code this service has for "the object
    /// store refused the write".
    fn answered(code: &str, said: Option<&str>, bucket: &str, key: &str) -> Self {
        let reported: String = code.chars().filter(char::is_ascii_alphanumeric).collect();
        let refusal = format!("the object {key} of bucket {bucket} was refused with {code}");
        Self {
            code: if reported.is_empty() {
                REFUSED_FAILURE_CODE.to_string()
            } else {
                reported
            },
            message: Self::sentence(&match said.map(str::trim).filter(|said| !said.is_empty()) {
                Some(said) => format!("{refusal}: {said}"),
                None => format!("{refusal}."),
            }),
        }
    }

    /// The one sentence this service words a failed export's `failureMessage` with: what the
    /// export could not do, then the answer the object store gave for it.
    fn sentence(answer: &str) -> String {
        format!("The export could not be written: {answer}")
    }

    /// The failure for a write the object store REFUSED, or `None` when the refusal was
    /// not an answer about the write at all.
    ///
    /// Every answer the store NAMED A CODE in is an answer about this write — the data is
    /// not in the bucket — so each one is the export's failure. Which failure it is comes
    /// from the one reading of an object store's answer this tree has
    /// ([`::service_common::s3_object_read::answered_refusal`]): the store saying it holds
    /// no such bucket, and the store saying the write is not permitted, are facts about the
    /// address the export was pointed at and are worded as this service words them; every
    /// other code is the store's own answer, carried as it gave it ([`Self::answered`]).
    ///
    /// Only a failure carrying NO code — an emulator assembled with no Amazon S3 to write
    /// into, or a call that could not be dispatched — establishes nothing about the write,
    /// so nothing is recorded against the caller's export and the gap is warned about
    /// instead.
    fn refusing<E: ProvideErrorMetadata + ::std::fmt::Debug>(
        error: &E,
        bucket: &str,
        key: &str,
    ) -> Option<Self> {
        use ::service_common::s3_object_read::ObjectRead;

        match ::service_common::s3_object_read::answered_refusal(error) {
            ObjectRead::Absent => Some(Self::no_such_bucket(bucket)),
            ObjectRead::Denied => Some(Self {
                code: "AccessDenied".to_string(),
                message: Self::sentence(&format!(
                    "access to the object {key} of bucket {bucket} is denied."
                )),
            }),
            // `Served` is an answer only a READ can get; for a refused write it is
            // unreachable, and either way the code the store named is what it answered
            // about this address.
            ObjectRead::Unreadable | ObjectRead::Served(_) => error
                .code()
                .map(|code| Self::answered(code, error.message(), bucket, key)),
            ObjectRead::Unanswered => {
                ::tracing::warn!(
                    bucket = %bucket,
                    key = %key,
                    error = ?error,
                    "nothing answered an export's write: this emulator has no Amazon S3 to \
                     write into, so no object was written"
                );
                None
            }
        }
    }
}

/// The `failureCode` of an export whose write the object store refused with a code the
/// modelled member can carry nothing of.
///
/// Every code Amazon S3 answers with is reported as the store named it ([`ExportFailure::answered`]);
/// this is what remains for one that holds no character the member's own pattern admits,
/// which is still the store refusing the write.
const REFUSED_FAILURE_CODE: &str = "ExportWriteRefused";

/// Where one export writes, as its own record states it: the bucket, the account that must
/// own it, and the server-side encryption its objects are stored under.
#[derive(Debug, Clone)]
pub struct ExportDestination {
    bucket: String,
    bucket_owner: Option<String>,
    sse_algorithm: Option<String>,
    sse_kms_key_id: Option<String>,
}

impl ExportDestination {
    /// The destination `export` was started for.
    pub fn of(export: &StoredExport) -> Self {
        Self {
            bucket: export.s3_bucket.clone(),
            bucket_owner: export.s3_bucket_owner.clone(),
            sse_algorithm: export.s3_sse_algorithm.clone(),
            sse_kms_key_id: export.s3_sse_kms_key_id.clone(),
        }
    }
}

/// The objects the export `export` writes for `domain` — the WHOLE artifact set of the
/// layout, which is what a client that removes an export's artifacts has to remove:
///
/// * the marker object [`STARTED_MARKER_FILE`], at the head of the export's own key space;
/// * one data file per data object, inside the DATA segment of that space, each named by
///   [`data_file_name`];
/// * the manifest file enumerating those data objects, and the manifest summary describing
///   the export, beside that segment;
/// * for each of those two manifests, the checksum object [`checksum_key`] names, carrying
///   the digest of the manifest's own bytes.
///
/// Every key sits inside the export's own written key space
/// ([`StoredExport::export_key_prefix`]), which carries the export's own id, so two
/// exports of one domain into one prefix never overwrite each other. The DATA objects are
/// keyed one segment deeper ([`StoredExport::export_data_key_prefix`]) while everything that
/// DESCRIBES the export sits beside that segment, so a client that lists the prefix it asked
/// for selects the export's items by that segment and reads everything outside it as
/// metadata. The summary carries the exported domain and the total of items this export
/// really carried, and the manifest file names each data object under `dataFileS3Key` — as
/// written, so a client that parses the manifest and a client that lists the prefix agree.
pub fn export_objects(export: &StoredExport, domain: &Domain) -> Vec<ExportObject> {
    let items: Vec<::serde_json::Value> = domain
        .items()
        .map(|(name, attributes)| item_document(name, attributes))
        .collect();
    let item_count = items.len();
    // ONE document carrying the exported items in order, so a reader parses the data file
    // whole and walks the items it holds; a domain holding none is an empty list rather
    // than no file, because the export of an empty domain is still an export that ran.
    let bodies: Vec<String> = vec![::serde_json::Value::Array(items).to_string()];
    let written = bodies.len();
    let data: Vec<ExportObject> = bodies
        .into_iter()
        .enumerate()
        .map(|(index, body)| ExportObject {
            key: format!(
                "{prefix}{file}",
                prefix = export.export_data_key_prefix(),
                file = data_file_name(index + 1, written),
            ),
            body,
            media_type: JSON_MEDIA_TYPE,
        })
        .collect();
    // One entry per data object this export wrote, each naming the object's own key and
    // how many items travel in it — the list a reader parses whole and walks, however many
    // data objects an export writes.
    let data_files: Vec<(String, usize)> = data
        .iter()
        .map(|object| (object.key.clone(), item_count))
        .collect();
    let manifest_file = data_file_entries(&data_files);
    let summary = ::serde_json::json!({
        "version": EXPORT_FORMAT_VERSION,
        "exportArn": export.export_arn,
        "exportId": export.export_id,
        "domainName": export.domain_name,
        "s3Bucket": export.s3_bucket,
        "s3KeyPrefix": export.s3_key_prefix,
        "itemsCount": item_count,
    });
    // The marker first: it says this export's run started writing into this key space, so
    // it is there from the first object onwards rather than after the data.
    let mut objects = vec![ExportObject {
        key: format!(
            "{prefix}{STARTED_MARKER_FILE}",
            prefix = export.export_key_prefix()
        ),
        body: String::new(),
        media_type: TEXT_MEDIA_TYPE,
    }];
    objects.extend(data);
    // Each manifest is followed by the checksum object of its own bytes, so a client that
    // fetched a manifest can tell it read the document this export wrote.
    for (key, body) in [
        (export.manifest_file_key(), manifest_file),
        (export.manifest_key(), summary.to_string()),
    ] {
        let digest = checksum_of(&body);
        let checksum = checksum_key(&key);
        objects.push(ExportObject {
            key,
            body,
            media_type: JSON_MEDIA_TYPE,
        });
        objects.push(ExportObject {
            key: checksum,
            body: digest,
            media_type: TEXT_MEDIA_TYPE,
        });
    }
    objects
}

/// The name of the data file that is number `number` of the `written` data files this one
/// export wrote: the layout's fixed stem, this file's own 1-based number among them and how
/// many there are, then the document's extension — so a reader of a key alone knows which
/// of how many data files it holds.
fn data_file_name(number: usize, written: usize) -> String {
    format!("{DATA_FILE_STEM}_{number}_{written}.{JSON_EXTENSION}")
}

/// The key of the checksum object that accompanies the document at `key`: the same name
/// with the digest's own extension ([`CHECKSUM_EXTENSION`]) in place of the document's, so
/// the two sit beside each other under one name.
fn checksum_key(key: &str) -> String {
    let stem = key
        .strip_suffix(&format!(".{JSON_EXTENSION}"))
        .unwrap_or(key);
    format!("{stem}.{CHECKSUM_EXTENSION}")
}

/// The digest a checksum object of this layout carries for `body`: its MD5, lowercase
/// hexadecimal, computed by the maintained implementation of that digest rather than by
/// anything written here.
fn checksum_of(body: &str) -> String {
    use ::md5::Digest;

    ::hex::encode(::md5::Md5::digest(body.as_bytes()))
}

/// The body of an export's manifest file: one document per data object, each naming that
/// object's key under `dataFileS3Key` and the number of items it carries, carried as a
/// list so a reader walks the entries the export wrote.
fn data_file_entries(data_files: &[(String, usize)]) -> String {
    let entries: Vec<::serde_json::Value> = data_files
        .iter()
        .map(|(key, item_count)| {
            ::serde_json::json!({ "dataFileS3Key": key, "itemCount": item_count })
        })
        .collect();
    ::serde_json::Value::Array(entries).to_string()
}

/// One item of the export's data: the item's own name, and one entry per attribute NAME
/// carrying the values stored under it.
///
/// An attribute is multi-valued — one name holds a set of values
/// ([`super::simpledb_domains`]) — so the values of one name travel together under that
/// name rather than as repeated single-valued entries.
fn item_document(item_name: &str, attributes: &ItemAttributes) -> ::serde_json::Value {
    let attributes: Vec<::serde_json::Value> = attributes
        .iter()
        .map(|(name, values)| {
            ::serde_json::json!({
                "name": name,
                "values": values.iter().collect::<Vec<&String>>(),
            })
        })
        .collect();
    ::serde_json::json!({ "itemName": item_name, "attributes": attributes })
}

/// Write `objects` into `destination` through this emulator's own Amazon S3, answering the
/// failure the export carries when the store refused the write and `None` when the data is
/// in the bucket.
///
/// The bucket is RESOLVED first, with the operation Amazon S3 documents for exactly that
/// question ([`::service_common::s3_client::bucket_is_absent`]): an export pointed at a
/// bucket the store does not hold has nowhere to write, and reporting its data written
/// would leave a caller believing in objects nothing ever wrote.
///
/// The writes then run in the order [`export_objects`] composed them, and the FIRST one the
/// store answers with a refusal ends the run carrying that answer ([`ExportFailure::refusing`]):
/// the objects after it were never written either, so the export failed whatever code the
/// store named.
///
/// Call it with NO state guard held — it awaits.
pub async fn run_export(
    ctx: &OperationContext<'_>,
    region: &str,
    destination: &ExportDestination,
    objects: &[ExportObject],
) -> Option<ExportFailure> {
    if ::service_common::s3_client::bucket_is_absent(ctx, region, &destination.bucket).await {
        return Some(ExportFailure::no_such_bucket(&destination.bucket));
    }
    let client = ::service_common::s3_client::s3_client(ctx.callback(), region);
    for object in objects {
        let mut write = client
            .put_object()
            .bucket(&destination.bucket)
            .key(&object.key)
            .content_type(object.media_type)
            .body(::aws_sdk_s3::primitives::ByteStream::from(
                object.body.clone().into_bytes(),
            ));
        // Every one of these is a parameter of the export's OWN record, so the objects are
        // stored under the encryption the start asked for, in the bucket the account the
        // start named owns — and a store that refuses any of that refuses the write, which
        // is the export's failure rather than a silent change of what it was asked for.
        if let Some(owner) = &destination.bucket_owner {
            write = write.expected_bucket_owner(owner);
        }
        if let Some(algorithm) = &destination.sse_algorithm {
            write = write.server_side_encryption(::aws_sdk_s3::types::ServerSideEncryption::from(
                s3_sse_algorithm(algorithm),
            ));
        }
        if let Some(key_id) = &destination.sse_kms_key_id {
            write = write.ssekms_key_id(key_id);
        }
        if let Err(error) = write.send().await {
            return ExportFailure::refusing(&error, &destination.bucket, &object.key);
        }
    }
    ::tracing::debug!(
        bucket = %destination.bucket,
        objects = objects.len(),
        "a domain export wrote its objects into the bucket it was started for"
    );
    None
}

/// The `ServerSideEncryption` Amazon S3 names for a modelled `s3SseAlgorithm` value.
fn s3_sse_algorithm(modelled: &str) -> &str {
    match modelled {
        SSE_ALGORITHM_KMS => S3_SSE_KMS,
        stated => stated,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    /// A record as `StartDomainExport` stores one, for the prefix `prefix`.
    fn stored(prefix: Option<&str>) -> StoredExport {
        let now = SystemTime::now();
        StoredExport {
            export_arn: "arn:aws:sdb:us-west-2:000000000000:domain/orders/export/e-1".to_string(),
            export_id: "e-1".to_string(),
            client_token: "token".to_string(),
            domain_name: "orders".to_string(),
            export_status: super::super::STATUS_PENDING.to_string(),
            requested_at: now,
            s3_bucket: "exports-bucket".to_string(),
            s3_key_prefix: prefix.map(str::to_string),
            s3_sse_algorithm: None,
            s3_sse_kms_key_id: None,
            s3_bucket_owner: None,
            export_manifest: None,
            export_data_cutoff_time: None,
            data_snapshot_at: now,
            failure_code: None,
            failure_message: None,
            in_progress_due_at: now + Duration::from_millis(1),
            succeeded_due_at: now + Duration::from_millis(2),
        }
    }

    /// A domain holding `items`, each with its own pairs, written the way `PutAttributes`
    /// writes them.
    fn domain_holding(items: &[(&str, &[(&str, &str)])]) -> super::super::ComAmazonawsSimpledbv2Simpledbv2State {
        use super::super::simpledb_domains::AttributeWrite;

        let mut store = super::super::ComAmazonawsSimpledbv2Simpledbv2State::default();
        store.create_domain("orders");
        for (item, pairs) in items {
            let writes: Vec<AttributeWrite> = pairs
                .iter()
                .map(|(name, value)| AttributeWrite {
                    name: (*name).to_string(),
                    value: (*value).to_string(),
                    replace: false,
                })
                .collect();
            store
                .put_item_attributes("orders", item, &writes, SystemTime::now())
                .expect("the seeded write is inside every bound");
        }
        store
    }

    /// One row of the table below: the case, the `s3KeyPrefix` the export names, and the
    /// items the exported domain holds, each with its own attribute pairs.
    type ObjectsRow<'a> = (
        &'a str,
        Option<&'a str>,
        &'a [(&'a str, &'a [(&'a str, &'a str)])],
    );

    /// RULE: the objects an export writes are its data file, the manifest file naming that
    /// data file and the manifest summary, all keyed under the prefix the start named, the
    /// service-fixed segment, the export's own id and the exported domain; the DATA file is
    /// keyed one segment deeper, inside the export's data key space, while the two manifests
    /// sit beside that segment; the data file carries one record per item of the domain with
    /// that item's own attributes, and the summary counts those items. The whole artifact
    /// SET of the layout — the marker and the manifests' checksums beside these three — is
    /// asserted over the assembled emulator by
    /// `tests/all/export_artifact_set.rs`.
    #[test]
    fn the_written_objects_are_the_domains_items_and_the_manifests() {
        let rows: &[ObjectsRow<'_>] = &[
            (
                "one item with one pair, under a prefix",
                Some("exports/"),
                &[("item-widget", &[("color", "blue")])],
            ),
            (
                "two items, one of them multi-valued, under no prefix at all",
                None,
                &[
                    ("item-a", &[("colour", "blue"), ("colour", "green")]),
                    ("item-b", &[("size", "large")]),
                ],
            ),
            ("a domain holding no items", Some("nested/prefix/"), &[]),
        ];
        for (case, prefix, items) in rows {
            let export = stored(*prefix);
            let store = domain_holding(items);
            let domain = store.domain("orders").expect("the seeded domain");
            let objects = export_objects(&export, domain);
            let keyed = |key: &str| objects.iter().find(|object| object.key == key).cloned();
            let data_key = format!(
                "{}{}",
                export.export_data_key_prefix(),
                data_file_name(1, 1)
            );
            let data = keyed(&data_key).unwrap_or_else(|| {
                panic!("case {case:?}: the data object {data_key:?} must be written, got {objects:?}")
            });
            // The data object is keyed INSIDE the data segment and the manifests beside it,
            // which is the selection a client that lists the prefix makes.
            let inside = format!("/{}/", super::super::EXPORT_DATA_KEY_SEGMENT);
            assert!(
                data.key.contains(&inside),
                "case {case:?}: the data object is keyed inside {inside:?}, got {:?}",
                data.key
            );
            for manifest in [export.manifest_key(), export.manifest_file_key()] {
                assert!(
                    !manifest.contains(&inside),
                    "case {case:?}: the manifest {manifest:?} sits beside {inside:?}"
                );
            }
            let lines: Vec<::serde_json::Value> = ::serde_json::from_str(&data.body)
                .unwrap_or_else(|error| panic!("case {case:?}: {:?}: {error}", data.body));
            assert_eq!(
                lines.len(),
                items.len(),
                "case {case:?}: one record per item of the domain, got {:?}",
                data.body
            );
            for (item, pairs) in *items {
                let document = lines
                    .iter()
                    .find(|document| document["itemName"] == *item)
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: the item {item:?} must be exported, got {lines:?}")
                    });
                for (name, value) in *pairs {
                    assert!(
                        document["attributes"].as_array().is_some_and(|written| written
                            .iter()
                            .any(|attribute| attribute["name"] == *name
                                && attribute["values"]
                                    .as_array()
                                    .is_some_and(|values| values.iter().any(|held| held == value)))),
                        "case {case:?}: the pair {name:?}={value:?} of {item:?} must be \
                         exported, got {document}"
                    );
                }
            }
            let summary_object = keyed(&export.manifest_key()).unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the manifest summary {:?} must be written, got {objects:?}",
                    export.manifest_key()
                )
            });
            let summary: ::serde_json::Value = ::serde_json::from_str(&summary_object.body)
                .unwrap_or_else(|error| panic!("case {case:?}: {:?}: {error}", summary_object.body));
            assert_eq!(
                summary["itemsCount"],
                ::serde_json::json!(items.len()),
                "case {case:?}: the summary counts the exported items, got {summary}"
            );
            assert_eq!(
                summary["domainName"],
                ::serde_json::json!(export.domain_name),
                "case {case:?}: the summary names the domain it is an export of, got {summary}"
            );
            let listing = keyed(&export.manifest_file_key()).unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the manifest file {:?} must be written, got {objects:?}",
                    export.manifest_file_key()
                )
            });
            let named: Vec<String> = ::serde_json::from_str::<Vec<::serde_json::Value>>(
                &listing.body,
            )
            .unwrap_or_else(|error| panic!("case {case:?}: {:?}: {error}", listing.body))
            .iter()
            .map(|entry| {
                entry["dataFileS3Key"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: every entry names its data file, got {entry}")
                    })
                    .to_string()
            })
            .collect();
            assert_eq!(
                named,
                vec![data_key.clone()],
                "case {case:?}: the manifest file enumerates the data objects written, got \
                 {:?}",
                listing.body
            );
            // The key the API PUBLISHES is a rendering, not an address: none of the objects
            // the run wrote is keyed at it.
            assert!(
                objects
                    .iter()
                    .all(|object| object.key != export.reported_manifest_key()),
                "case {case:?}: no object may be written at the published rendering {:?}, \
                 got {objects:?}",
                export.reported_manifest_key()
            );
        }
    }

    /// A refusal carrying the error metadata the object store's own answer carries, so the
    /// reading below is driven by what the store ANSWERED rather than by a round trip into
    /// it.
    #[derive(Debug)]
    struct Answered(::aws_smithy_types::error::ErrorMetadata);

    impl Answered {
        /// An answer naming `code`, with the sentence the store worded for it.
        fn with_code(code: &str, said: Option<&str>) -> Self {
            let mut metadata = ::aws_smithy_types::error::ErrorMetadata::builder().code(code);
            if let Some(said) = said {
                metadata = metadata.message(said);
            }
            Self(metadata.build())
        }

        /// A failure naming no code at all — nothing answered the write.
        fn unanswered() -> Self {
            Self(::aws_smithy_types::error::ErrorMetadata::builder().build())
        }
    }

    impl ProvideErrorMetadata for Answered {
        fn meta(&self) -> &::aws_smithy_types::error::ErrorMetadata {
            &self.0
        }
    }

    /// One row: the case, the answer the object store gave the write, and the failure the
    /// export then carries — its `failureCode` and the text its `failureMessage` states —
    /// or `None` for an answer that establishes nothing about the write.
    type RefusalRow<'a> = (
        &'a str,
        Answered,
        Option<(&'a str, &'a [&'a str])>,
    );

    /// The bucket and key every row below refuses the write of.
    const REFUSED_BUCKET: &str = "exports-bucket";
    const REFUSED_KEY: &str = "exports/AWSSimpleDB/e-1/orders/_started";

    /// RULE: an export's write the object store ANSWERED with a code of its own stored no
    /// object, whatever that code is, so the export carries that answer as its failure —
    /// the code the store named (in the form the modelled `failureCode` admits) and the
    /// store's own sentence — and only a failure naming NO code at all (nothing answered
    /// the write) leaves the export with no failure to report.
    ///
    /// The rows span what the rule generalises over: the two answers this service words
    /// itself, a code qualified by the service that raised it inside the store, a code
    /// about the object's own address, an answer carrying no sentence, a code holding
    /// nothing the modelled member admits, and no code at all.
    #[test]
    fn every_code_the_object_store_answers_a_write_with_is_the_exports_failure() {
        let rows: &[RefusalRow<'_>] = &[
            (
                "the store holds no such bucket",
                Answered::with_code("NoSuchBucket", Some("The specified bucket does not exist")),
                Some(("NoSuchBucket", &[REFUSED_BUCKET])),
            ),
            (
                "the write is not permitted",
                Answered::with_code("AccessDenied", Some("Access Denied")),
                Some(("AccessDenied", &[REFUSED_BUCKET, REFUSED_KEY])),
            ),
            (
                "every access to the bucket is disabled",
                Answered::with_code("AllAccessDisabled", None),
                Some(("AccessDenied", &[REFUSED_BUCKET, REFUSED_KEY])),
            ),
            (
                "the store relays a refusal raised inside the key service",
                Answered::with_code(
                    "KMS.NotFoundException",
                    Some("Invalid keyId 1234abcd"),
                ),
                Some((
                    "KMSNotFoundException",
                    &["KMS.NotFoundException", "Invalid keyId 1234abcd"],
                )),
            ),
            (
                "the composed key is longer than the store stores",
                Answered::with_code(
                    "KeyTooLongError",
                    Some("Your key is too long"),
                ),
                Some((
                    "KeyTooLongError",
                    &[REFUSED_KEY, "Your key is too long"],
                )),
            ),
            (
                "an answer carrying no sentence of its own",
                Answered::with_code("InvalidRequest", None),
                Some(("InvalidRequest", &[REFUSED_BUCKET, REFUSED_KEY])),
            ),
            (
                "a code holding nothing the modelled member admits",
                Answered::with_code("...", Some("nothing nameable")),
                Some((REFUSED_FAILURE_CODE, &["nothing nameable"])),
            ),
            (
                "nothing answered the write at all",
                Answered::unanswered(),
                None,
            ),
        ];
        for (case, answer, expected) in rows {
            let actual = ExportFailure::refusing(answer, REFUSED_BUCKET, REFUSED_KEY);
            let Some((code, stated)) = expected else {
                assert!(
                    actual.is_none(),
                    "case {case:?}: expected no failure, got {actual:?}"
                );
                continue;
            };
            let failure = actual.clone().unwrap_or_else(|| {
                panic!("case {case:?}: expected the failure {code:?}, got {actual:?}")
            });
            assert_eq!(
                failure.code, *code,
                "case {case:?}: expected the failure code {code:?}, got {:?}",
                failure.code
            );
            // The modelled `failureCode` is `@length(1,)` and `@pattern("^[a-zA-Z0-9]+$")`
            // (source: `smithy_query(query="shape",shape="FailureCode")`), so whatever the
            // store answered, what the export publishes is inside it.
            assert!(
                !failure.code.is_empty()
                    && failure.code.chars().all(|held| held.is_ascii_alphanumeric()),
                "case {case:?}: the published failure code is alphanumeric, got {:?}",
                failure.code
            );
            for fragment in *stated {
                assert!(
                    failure.message.contains(fragment),
                    "case {case:?}: the failure message states {fragment:?}, got {:?}",
                    failure.message
                );
            }
        }
    }

    /// RULE: the encryption Amazon S3 is asked for is the one the modelled value names.
    #[test]
    fn the_requested_encryption_is_the_object_stores_own_spelling() {
        let rows: &[(&str, &str, &str)] = &[
            ("SSE-S3", "AES256", "AES256"),
            ("SSE-KMS", SSE_ALGORITHM_KMS, S3_SSE_KMS),
        ];
        for (case, modelled, expected) in rows {
            let actual = s3_sse_algorithm(modelled);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
