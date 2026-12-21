// SPDX-License-Identifier: CC0-1.0

//! What a call is refused for AHEAD of its request document, for the operations that publish
//! such a refusal.
//!
//! S3 does not let a schema refusal speak first. A request whose document does not validate
//! against the published schema and whose addressed resource is ALSO absent, or in a state the
//! operation requires it not to be in, is refused about the RESOURCE — and a payload element
//! the published schema names that the operation does not support is refused as that element,
//! not as a shape the service cannot read. Each of those refusals carries its own code, its
//! own status and the contextual members its class names the resource by, which is what a
//! client branches on; the schema refusal carries one code, one 400 and one fixed sentence
//! about XML.
//!
//! A handler already answers these in this order: every operation of this crate resolves the
//! bucket and the object it addresses, and judges the state it requires of them, before it
//! reads anything its payload asks for. What a handler cannot do is answer at all for a
//! request whose document the codec could not BUILD its input from — the framework refuses
//! such a request before any handler runs. The judges here are those same refusals, read off
//! the request, consulted by [`super::readable_document::ReadableDocument`] exactly when the
//! document failed to read.
//!
//! Each judge reads the request through the notes the document read recorded — the bucket and
//! the object the request addresses (`crate::state::addressed_bucket`) and the document as it
//! arrived (`crate::service::wire::request_document`) — so the address it judges is the one
//! the operation behind it would have been handed, in either addressing style.

use std::sync::Arc;

use aws_smithy_runtime_api::http::Request as RtRequest;

use super::readable_document::{AheadJudge, AheadOfTheDocument};
use crate::scaffolded::ErrorDetail;

impl AheadOfTheDocument {
    /// A refusal carrying its code, its published status and its sentence, about no resource
    /// the error document has a member for.
    fn new(code: &'static str, status: u16, message: impl Into<String>) -> Self {
        Self {
            code,
            status,
            message: message.into(),
            detail: None,
        }
    }

    /// The same, naming the resource its class's error document carries.
    #[must_use]
    fn naming(mut self, detail: ErrorDetail) -> Self {
        self.detail = Some(detail);
        self
    }
}

/// The status S3's published error list carries for a resource that is not there: 404, the
/// status `NoSuchBucket` goes out at — and the one `NoSuchKey` carries too
/// ([`crate::state::NO_SUCH_KEY_STATUS`]).
const NOT_FOUND_STATUS: u16 = crate::state::NO_SUCH_KEY_STATUS;

/// The 404 every bucket-scoped call of this service answers an address this emulator holds no
/// bucket for, naming the bucket in the `<BucketName>` its document carries — worded through
/// the one place that chooses this code's sentence for the surface the name belongs to
/// ([`crate::state::no_such_bucket_message`]).
fn no_such_bucket(bucket: &str) -> AheadOfTheDocument {
    AheadOfTheDocument::new(
        crate::state::NO_SUCH_BUCKET_CODE,
        NOT_FOUND_STATUS,
        crate::state::no_such_bucket_message(bucket),
    )
    .naming(ErrorDetail::Bucket(bucket.to_string()))
}

/// The 404 an object-scoped call answers an address whose bucket this emulator holds but whose
/// object it does not, naming the key — and the version the request named — in the members
/// `NoSuchKey`'s document carries them in
/// (`crate::scaffolded::OBJECT_SCOPED_ERROR_CODES`).
fn no_such_key(key: &str, version_id: Option<&str>) -> AheadOfTheDocument {
    AheadOfTheDocument::new(
        crate::state::NO_SUCH_KEY_CODE,
        NOT_FOUND_STATUS,
        crate::state::NO_SUCH_KEY_MESSAGE,
    )
    .naming(ErrorDetail::Object {
        key: key.to_string(),
        version_id: version_id.map(str::to_string),
    })
}

/// What `operation` is refused for ahead of its request document, or `None` for one that
/// publishes no such refusal — in which case a document the published schema cannot read is
/// answered by the schema refusal alone.
///
/// ONE catalog, so which operations judge their resource ahead of their document is stated in
/// a single place rather than at each row of the routing tables.
pub fn judge<Eng: Send + Sync + 'static>(operation: &str, engine: &Arc<Eng>) -> Option<AheadJudge> {
    match operation {
        "PutBucketReplication" => Some(replication_precondition(engine)),
        "RestoreObject" => Some(restorable_object(engine)),
        "UpdateObjectEncryption" => Some(object_encryption_target(engine)),
        _ => None,
    }
}

/// What `RestoreObject` is refused for ahead of its `RestoreRequest`: the OBJECT it addresses,
/// and the storage class that object is in.
///
/// "Restores an archived copy of an object back into Amazon S3" (this operation's own
/// documentation): only an object that IS archived has a copy to restore, so a version in any
/// other storage class bars the call whatever the request asks for — the STATE the object is in
/// is what refuses it, which is `InvalidObjectState` at its own 403 with the class the version
/// is actually in named in the member that error document carries it in. A schema refusal in
/// its place is a 400 about XML: retry logic keyed on the object-state 403 never fires for it.
///
/// The same judgement the handler makes, in the same place in the order
/// (`crate::ops::restore_object`, which resolves the address and the class before it reads a
/// single member of the request's document), kept for a request whose document never reaches
/// it.
///
/// A version that is a DELETE MARKER is left alone: the bucket holds that version, and what an
/// object-level call on a marker earns carries headers of its own
/// (`crate::scaffolded::Scaffolded::delete_marker_method_not_allowed`), which the handler
/// answers.
pub fn restorable_object<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> AheadJudge {
    let engine = Arc::clone(engine);
    Box::new(move |_req: &RtRequest| {
        let addressed = crate::state::addressed_bucket::addressed()?;
        let object = crate::state::addressed_bucket::addressed_object()?;
        let state = crate::state::service_state(&*engine)?;
        let store = state.lock();
        let Some(bucket) = store.bucket(&addressed) else {
            return Some(no_such_bucket(&addressed));
        };
        let version_id = object.version_id.as_deref();
        if version_id
            .and_then(|named| bucket.delete_marker_version(&object.key, named))
            .is_some()
        {
            return None;
        }
        let Some(held) = bucket.addressed_object(&object.key, version_id) else {
            return Some(match version_id {
                Some(_) => no_such_version(&object.key, version_id),
                None => no_such_key(&object.key, version_id),
            });
        };
        if crate::state::ARCHIVED_STORAGE_CLASSES.contains(&held.storage_class.as_str()) {
            return None;
        }
        Some(
            AheadOfTheDocument::new(
                crate::state::INVALID_OBJECT_STATE_CODE,
                crate::state::INVALID_OBJECT_STATE_STATUS,
                crate::state::RESTORE_NOT_ALLOWED_MESSAGE,
            )
            .naming(ErrorDetail::StorageClass(held.storage_class.clone())),
        )
    })
}

/// The 404 for an address naming a VERSION the bucket does not hold, which is the not-found
/// code S3 publishes for a version rather than for a key.
fn no_such_version(key: &str, version_id: Option<&str>) -> AheadOfTheDocument {
    AheadOfTheDocument::new(
        crate::state::NO_SUCH_VERSION_CODE,
        NOT_FOUND_STATUS,
        crate::state::NO_SUCH_VERSION_MESSAGE,
    )
    .naming(ErrorDetail::Object {
        key: key.to_string(),
        version_id: version_id.map(str::to_string),
    })
}

/// What `UpdateObjectEncryption` is refused for ahead of its payload: the OBJECT it addresses,
/// and then the encryption type that payload names as the object's new one.
///
/// Both are refusals that operation's own handler makes for a payload the codec could read —
/// the address is resolved before anything the request asks for is read, and the payload's
/// type is the one thing the request asks for — so this is the same order, kept for a request
/// whose payload the codec could not read at all. Its payload is a UNION of exactly one member
/// (`smithy_query(query="shape",shape="ObjectEncryption")`), so every document naming another
/// encryption type is one the codec builds nothing from.
pub fn object_encryption_target<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> AheadJudge {
    let engine = Arc::clone(engine);
    Box::new(move |_req: &RtRequest| {
        let addressed = crate::state::addressed_bucket::addressed()?;
        let object = crate::state::addressed_bucket::addressed_object()?;
        let state = crate::state::service_state(&*engine)?;
        let store = state.lock();
        let Some(bucket) = store.bucket(&addressed) else {
            return Some(no_such_bucket(&addressed));
        };
        let version_id = object.version_id.as_deref();
        let held = match version_id {
            None => bucket.current_version(&object.key),
            Some(version_id) => bucket.stored_version(&object.key, version_id),
        };
        if held.is_none() {
            return Some(no_such_key(&object.key, version_id));
        }
        drop(store);
        // The TYPE the payload asks the object to be re-encrypted under, as the document
        // spelled it: a type the API publishes for this payload that this operation does not
        // accept as a target is refused as that type. A union's set member is the one child
        // element of its container, read through the crate's one reading of a document's
        // elements ([`crate::state::document_root_child_element`]).
        let document = crate::service::wire::request_document()?;
        let named = crate::state::document_root_child_element(&document)?;
        unsupported_target_type(&named)
    })
}

/// The refusal a target encryption type `named` earns, or `None` for the one type this
/// operation accepts and for an element that names no encryption type at all.
///
/// Three published types are not targets this operation accepts, and the API says so in two
/// sentences:
///
/// * SSE-S3, which the payload's own documentation publishes beside the one member the union
///   declares ("Valid Values: `SSES3` | `SSEKMS`",
///   `smithy_query(query="shape",shape="ObjectEncryption")`) and which the operation states
///   outright it will not take ("you cannot specify SSE-S3 encryption as the requested new
///   encryption type"). Recorded behaviour words that one as a statement about the TYPE the
///   request named, which is the one variable part of the sentence
///   ([`unsupported_target_type_message`]);
/// * DSSE-KMS and SSE-C, the two the operation's own list of `InvalidRequest` messages names
///   as types it does not update to, under the sentence it publishes for them
///   ([`UNSUPPORTED_TARGET_FAMILY_MESSAGE`]).
///
/// An element naming none of them, and the member the union does declare, are left alone: the
/// first is a document the published schema cannot read at all and the second is the payload
/// this operation serves.
fn unsupported_target_type(named: &str) -> Option<AheadOfTheDocument> {
    if SSE_S3_TARGET_TYPES.contains(&named) {
        return Some(AheadOfTheDocument::new(
            crate::state::INVALID_REQUEST_CODE,
            crate::state::INVALID_REQUEST_STATUS,
            unsupported_target_type_message(named),
        ));
    }
    if UNSUPPORTED_TARGET_FAMILIES.contains(&named) {
        return Some(AheadOfTheDocument::new(
            crate::state::INVALID_REQUEST_CODE,
            crate::state::INVALID_REQUEST_STATUS,
            UNSUPPORTED_TARGET_FAMILY_MESSAGE,
        ));
    }
    None
}

/// How the payload names server-side encryption with Amazon S3 managed keys: the value the
/// union's own documentation publishes (`SSES3`) and the hyphenated spelling S3's documents
/// and clients write it in, which is the form the member the union DOES declare carries
/// (`ObjectEncryption$SSEKMS`'s `@xmlName` is `SSE-KMS`).
const SSE_S3_TARGET_TYPES: [&str; 2] = ["SSE-S3", "SSES3"];

/// And the two encryption types this operation's own list of `InvalidRequest` messages names
/// as targets it does not update to, each spelled as that list spells it.
const UNSUPPORTED_TARGET_FAMILIES: [&str; 2] = ["DSSE-KMS", "SSE-C"];

/// The `<Message>` S3 answers a target encryption type it publishes but does not update to.
///
/// Recorded behaviour: FIXED text around the quoted type, which is the one variable part and
/// comes from the request's own document — the sentence states which type was asked for and
/// nothing else about the object, the bucket or the key.
fn unsupported_target_type_message(encryption_type: &str) -> String {
    format!("Target encryption type '{encryption_type}' is not supported.")
}

/// The sentence this operation publishes for the other two: "the `UpdateObjectEncryption`
/// operation doesn't support updating the encryption type to DSSE-KMS or SSE-C. Modify the
/// request to specify SSE-KMS for the updated encryption type, and then try again."
/// (`smithy_query(query="doc",shape="UpdateObjectEncryption")`, its list of `InvalidRequest`
/// messages). FIXED text, naming both types and what to send instead.
const UNSUPPORTED_TARGET_FAMILY_MESSAGE: &str =
    "The UpdateObjectEncryption operation doesn't support updating the encryption type to \
     DSSE-KMS or SSE-C. Modify the request to specify SSE-KMS for the updated encryption \
     type, and then try again.";

/// What `PutBucketReplication` is refused for ahead of its configuration document: the BUCKET
/// it addresses, and the versioning state a replication configuration requires of it.
///
/// "Replication requires versioning to be enabled on both the source and destination buckets"
/// (Amazon S3 User Guide, *Replication requirements*; this operation's own documentation points
/// at the same requirement), so a bucket without it can carry no replication configuration
/// whatever the document says — which is a request S3 cannot carry out rather than a payload it
/// cannot read. The same judgement the handler makes, in the same place in the order
/// (`crate::ops::put_bucket_replication`, which answers it before a single rule of the
/// configuration is read), kept for a request whose document never reaches it.
pub fn replication_precondition<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> AheadJudge {
    let engine = Arc::clone(engine);
    Box::new(move |_req: &RtRequest| {
        let addressed = crate::state::addressed_bucket::addressed()?;
        let state = crate::state::service_state(&*engine)?;
        let store = state.lock();
        let Some(bucket) = store.bucket(&addressed) else {
            return Some(no_such_bucket(&addressed));
        };
        if bucket.versioning_enabled() {
            return None;
        }
        Some(AheadOfTheDocument::new(
            crate::state::INVALID_REQUEST_CODE,
            crate::state::INVALID_REQUEST_STATUS,
            crate::state::replication_requires_versioning_message(),
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the type a target-encryption payload names is the local name of the one child
    /// element of its container, whatever namespace prefix, attributes or layout the document
    /// wrote it with — and a container that names no child element names no type.
    #[test]
    fn the_named_target_type_is_the_containers_one_child_element() {
        let rows: [(&str, &str, Option<&str>); 6] = [
            (
                "the member the union declares",
                "<ObjectEncryption><SSE-KMS><KMSKeyArn>arn</KMSKeyArn></SSE-KMS></ObjectEncryption>",
                Some("SSE-KMS"),
            ),
            (
                "a type the union does not declare",
                "<ObjectEncryption><SSE-S3></SSE-S3></ObjectEncryption>",
                Some("SSE-S3"),
            ),
            (
                "the same, written self-closing",
                "<ObjectEncryption><SSE-S3/></ObjectEncryption>",
                Some("SSE-S3"),
            ),
            (
                "the same, under a namespace prefix",
                "<s3:ObjectEncryption xmlns:s3=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
                 <s3:SSE-S3/></s3:ObjectEncryption>",
                Some("SSE-S3"),
            ),
            (
                "a container naming nothing",
                "<ObjectEncryption></ObjectEncryption>",
                None,
            ),
            (
                "a container naming nothing, written self-closing",
                "<ObjectEncryption/>",
                None,
            ),
        ];
        for (case, document, expected) in rows {
            let named = crate::state::document_root_child_element(document.as_bytes());
            assert_eq!(
                named.as_deref(),
                expected,
                "case {case:?}: expected the named type {expected:?}, got {named:?}"
            );
        }
    }

    /// RULE: every target encryption type the API publishes for this payload other than the
    /// one member its union declares is refused as a request S3 cannot carry out, naming the
    /// type the request asked for; the declared member and an element that is no published
    /// type are left to the layers behind.
    #[test]
    fn an_unsupported_target_type_is_refused_as_the_type_it_names() {
        let rows: [(&str, Option<&str>); 7] = [
            ("SSE-S3", Some("Target encryption type 'SSE-S3' is not supported.")),
            ("SSES3", Some("Target encryption type 'SSES3' is not supported.")),
            ("DSSE-KMS", Some(UNSUPPORTED_TARGET_FAMILY_MESSAGE)),
            ("SSE-C", Some(UNSUPPORTED_TARGET_FAMILY_MESSAGE)),
            // The one member the union declares, under both the name the codec binds and the
            // name the API publishes.
            ("SSE-KMS", None),
            ("SSEKMS", None),
            // An element that names no encryption type at all.
            ("NotAnEncryptionType", None),
        ];
        for (named, expected) in rows {
            let refusal = unsupported_target_type(named);
            let message = refusal.as_ref().map(|refusal| refusal.message.as_str());
            assert_eq!(
                message, expected,
                "case {named:?}: expected the message {expected:?}, got {message:?}"
            );
            if let Some(refusal) = refusal {
                assert_eq!(
                    refusal.code,
                    crate::state::INVALID_REQUEST_CODE,
                    "case {named:?}: expected the request refusal's own code, got {:?}",
                    refusal.code
                );
                assert_eq!(
                    refusal.status,
                    crate::state::INVALID_REQUEST_STATUS,
                    "case {named:?}: expected that code's published status, got {}",
                    refusal.status
                );
            }
        }
    }
}
