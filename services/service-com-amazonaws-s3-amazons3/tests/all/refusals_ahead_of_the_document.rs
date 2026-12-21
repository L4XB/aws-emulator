// SPDX-License-Identifier: CC0-1.0

//! The refusals S3 answers AHEAD of a request's document, and the one it answers for the
//! document itself.
//!
//! The rule under test: a request whose XML document does not validate against the schema S3
//! publishes for it is refused for that document ONLY when nothing about the call already
//! refuses it. What S3 decides first is the RESOURCE the request addresses — whether this
//! emulator holds it, and whether the state that operation requires of it holds — and then a
//! payload element the published schema names that the operation does not support; each of
//! those carries its own code, its own HTTP status and the contextual member its error document
//! names the resource or the value by. Only then is the document's own shape reported, with the
//! one code and the one fixed sentence that class carries.
//!
//! Why it matters: the refusals ask the caller for completely different things, and a client
//! cannot tell them apart from a schema refusal. "The object is gone" (404) and "no copy can be
//! restored from this storage class" (403) are states a retry loop branches on; "fix your XML"
//! (400) is not, so a caller handed the schema refusal in their place re-sends the same
//! document against the same missing object forever.
//!
//! The tables span what the rule generalises over: the OPERATION whose precondition is judged
//! (an object re-encryption, a replication configuration, an archive restore), WHY the document
//! does not read (a payload naming an encryption type the operation does not update to, a
//! configuration missing an element its schema requires, a member carrying text where the
//! schema declares an integer), and the kind of precondition (a resource that is not there, a
//! bucket whose versioning is off, an object whose storage class bars the call). Every
//! assertion drives a real HTTP request through the router, so what is pinned is the wire
//! document.

use service_com_amazonaws_s3_amazons3::state::{
    no_such_bucket_message, INVALID_OBJECT_STATE_CODE, INVALID_REQUEST_CODE,
    MALFORMED_XML_MESSAGE, NO_SUCH_BUCKET_CODE, NO_SUCH_KEY_CODE, NO_SUCH_KEY_MESSAGE,
    RESTORE_NOT_ALLOWED_MESSAGE,
};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{create_bucket, router, send, Answer};
use super::object_and_tagging_roundtrip::{bucket, put_object, text};

/// The XML namespace every S3 client puts on a request payload.
const XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The bytes the objects of this suite hold.
const PAYLOAD: &[u8] = b"ahead-of-the-document";

/// The code S3 publishes for a document that "was not well-formed or did not validate against
/// our published schema".
const MALFORMED_XML: &str = "MalformedXML";

/// An `ObjectEncryption` payload naming `encryption_type` as the object's new encryption type.
fn object_encryption(encryption_type: &str) -> String {
    format!(
        "<ObjectEncryption xmlns=\"{XMLNS}\"><{encryption_type}>\
         <KMSKeyArn>arn:aws:kms:us-east-1:000000000000:key/\
         11111111-2222-3333-4444-555555555555</KMSKeyArn>\
         </{encryption_type}></ObjectEncryption>"
    )
}

/// Assert `answer` carries `status`, `code` and `message`.
fn assert_refused(case: &str, answer: &Answer, status: u16, code: &str, message: &str) {
    assert_eq!(
        answer.status, status,
        "case {case:?}: expected HTTP {status}, got {} with body {:?}",
        answer.status,
        text(answer)
    );
    assert_eq!(
        answer.error_code(),
        code,
        "case {case:?}: expected the code {code:?}, got {:?} in {:?}",
        answer.error_code(),
        text(answer)
    );
    assert_eq!(
        answer.error_message(),
        message,
        "case {case:?}: expected the message {message:?}, got {:?}",
        answer.error_message()
    );
}

/// RULE: the OBJECT an encryption update addresses is resolved before its payload is judged, so
/// an address this emulator holds no object for is answered about the object — 404 `NoSuchKey`
/// naming the key its error document carries — whatever that payload says.
#[tokio::test]
async fn an_encryption_update_resolves_its_object_before_its_payload() {
    let router = router();
    let name = "ahead-encryption-object";
    bucket(&router, name).await;
    let held = "held.bin";
    put_object(&router, name, held, PAYLOAD, &[]).await;

    // The rows differ along WHY the payload would not read on its own: a type the operation
    // does not update to, a container naming no type at all, and a member carrying text where
    // the schema declares a boolean. Each is sent against a key the bucket does not hold.
    let absent = "absent/object.bin";
    let rows: [(&str, String); 3] = [
        (
            "a payload naming an unsupported target type",
            object_encryption("SSE-S3"),
        ),
        (
            "a payload naming no type at all",
            format!("<ObjectEncryption xmlns=\"{XMLNS}\"/>"),
        ),
        (
            "a payload whose flag carries text the schema does not admit",
            format!(
                "<ObjectEncryption xmlns=\"{XMLNS}\"><SSE-KMS>\
                 <KMSKeyArn>arn:aws:kms:us-east-1:000000000000:key/\
                 11111111-2222-3333-4444-555555555555</KMSKeyArn>\
                 <BucketKeyEnabled>yes</BucketKeyEnabled></SSE-KMS></ObjectEncryption>"
            ),
        ),
    ];
    for (case, payload) in rows {
        let refused = send(
            &router,
            "PUT",
            &format!("/{name}/{absent}?encryption"),
            &[],
            &payload,
        )
        .await;
        assert_refused(case, &refused, 404, NO_SUCH_KEY_CODE, NO_SUCH_KEY_MESSAGE);
        assert_eq!(
            refused.element("Key").as_deref(),
            Some(absent),
            "case {case:?}: the refusal must name the key it is about, got {:?} in {:?}",
            refused.element("Key"),
            text(&refused)
        );
    }

    // And a bucket this emulator holds nothing for is answered about the BUCKET, under the same
    // payloads.
    let refused = send(
        &router,
        "PUT",
        &format!("/ahead-encryption-no-such-bucket/{held}?encryption"),
        &[],
        &object_encryption("SSE-S3"),
    )
    .await;
    assert_refused(
        "a bucket this emulator does not hold",
        &refused,
        404,
        NO_SUCH_BUCKET_CODE,
        no_such_bucket_message("ahead-encryption-no-such-bucket"),
    );
    assert_eq!(
        refused.element("BucketName").as_deref(),
        Some("ahead-encryption-no-such-bucket"),
        "the refusal must name the bucket it is about, got {:?} in {:?}",
        refused.element("BucketName"),
        text(&refused)
    );
}

/// RULE: an encryption type the payload NAMES that this operation does not update to is refused
/// as that type — a request S3 cannot carry out, naming the type the request asked for — where a
/// payload naming no type at all is the document the published schema cannot read.
#[tokio::test]
async fn an_unsupported_target_encryption_type_is_refused_as_the_type_it_names() {
    let router = router();
    let name = "ahead-encryption-type";
    bucket(&router, name).await;
    let key = "re-encrypted.bin";
    put_object(&router, name, key, PAYLOAD, &[]).await;

    // The rows differ along the type the payload names: the two spellings the payload's own
    // documentation publishes for S3-managed keys ("Valid Values: SSES3 | SSEKMS",
    // `smithy_query(query="shape",shape="ObjectEncryption")`), the two this operation's own
    // list of `InvalidRequest` messages names as types it does not update to, and a container
    // that names no encryption type at all.
    let family = "The UpdateObjectEncryption operation doesn't support updating the encryption \
                  type to DSSE-KMS or SSE-C. Modify the request to specify SSE-KMS for the \
                  updated encryption type, and then try again.";
    let rows: [(&str, String, &str, &str); 5] = [
        (
            "SSE-S3",
            object_encryption("SSE-S3"),
            INVALID_REQUEST_CODE,
            "Target encryption type 'SSE-S3' is not supported.",
        ),
        (
            "SSES3",
            object_encryption("SSES3"),
            INVALID_REQUEST_CODE,
            "Target encryption type 'SSES3' is not supported.",
        ),
        (
            "DSSE-KMS",
            object_encryption("DSSE-KMS"),
            INVALID_REQUEST_CODE,
            family,
        ),
        (
            "SSE-C",
            object_encryption("SSE-C"),
            INVALID_REQUEST_CODE,
            family,
        ),
        (
            "no type at all",
            format!("<ObjectEncryption xmlns=\"{XMLNS}\"></ObjectEncryption>"),
            MALFORMED_XML,
            MALFORMED_XML_MESSAGE,
        ),
    ];
    for (case, payload, code, message) in rows {
        let refused = send(
            &router,
            "PUT",
            &format!("/{name}/{key}?encryption"),
            &[],
            &payload,
        )
        .await;
        assert_refused(case, &refused, 400, code, message);
    }
}

/// RULE: a bucket whose versioning is not enabled can carry no replication configuration, and
/// that is decided before the configuration document is judged — so a request against such a
/// bucket is answered about the bucket's state whatever its document says.
#[tokio::test]
async fn a_replication_configuration_judges_the_buckets_versioning_before_its_document() {
    let router = router();
    let name = "ahead-replication-versioning";
    create_bucket(&router, name, None, None).await;

    // The rows differ along WHY the document would not read on its own: a rule missing the
    // destination its schema requires, a rule missing its status, a container naming no rule,
    // and a document that reads perfectly well.
    let role = "arn:aws:iam::000000000000:role/replication";
    let rows: [(&str, String); 4] = [
        (
            "a rule naming no Destination",
            format!(
                "<ReplicationConfiguration xmlns=\"{XMLNS}\"><Role>{role}</Role>\
                 <Rule><ID>r</ID><Prefix></Prefix><Status>Enabled</Status></Rule>\
                 </ReplicationConfiguration>"
            ),
        ),
        (
            "a rule naming no Status",
            format!(
                "<ReplicationConfiguration xmlns=\"{XMLNS}\"><Role>{role}</Role>\
                 <Rule><ID>r</ID><Prefix></Prefix>\
                 <Destination><Bucket>arn:aws:s3:::elsewhere</Bucket></Destination></Rule>\
                 </ReplicationConfiguration>"
            ),
        ),
        (
            "a container naming no Rule",
            format!(
                "<ReplicationConfiguration xmlns=\"{XMLNS}\"><Role>{role}</Role>\
                 </ReplicationConfiguration>"
            ),
        ),
        (
            "a configuration the schema reads",
            format!(
                "<ReplicationConfiguration xmlns=\"{XMLNS}\"><Role>{role}</Role>\
                 <Rule><ID>r</ID><Prefix></Prefix><Status>Enabled</Status>\
                 <Destination><Bucket>arn:aws:s3:::elsewhere</Bucket></Destination></Rule>\
                 </ReplicationConfiguration>"
            ),
        ),
    ];
    for (case, document) in rows {
        let refused = send(
            &router,
            "PUT",
            &format!("/{name}?replication"),
            &[],
            &document,
        )
        .await;
        assert_refused(
            case,
            &refused,
            400,
            INVALID_REQUEST_CODE,
            "Versioning must be 'Enabled' on the bucket to apply a replication configuration",
        );
    }
}

/// RULE: the storage class the addressed object is in bars a restore before the
/// `RestoreRequest` is judged — so a restore of an object no copy can be restored from is
/// answered 403 `InvalidObjectState`, naming that class, whatever its document asks for.
#[tokio::test]
async fn a_restore_judges_the_objects_storage_class_before_its_request_document() {
    let router = router();
    let name = "ahead-restore-class";
    bucket(&router, name).await;
    let key = "standard.bin";
    put_object(&router, name, key, PAYLOAD, &[]).await;

    // The rows differ along the document the restore carries: the container's own `Tier`
    // (which belongs to the other job this operation serves, so a regular restore naming it is
    // a document the published schema does not admit), a member naming the select job, a
    // lifetime the schema cannot read, and a document that reads perfectly well.
    let rows: [(&str, String); 4] = [
        (
            "a container naming the select job's Tier",
            format!("<RestoreRequest xmlns=\"{XMLNS}\"><Days>1</Days><Tier>Bulk</Tier></RestoreRequest>"),
        ),
        (
            "a container naming the select job's Type",
            format!("<RestoreRequest xmlns=\"{XMLNS}\"><Days>1</Days><Type>SELECT</Type></RestoreRequest>"),
        ),
        (
            "a lifetime the schema cannot read",
            format!("<RestoreRequest xmlns=\"{XMLNS}\"><Days>soon</Days></RestoreRequest>"),
        ),
        (
            "a request the schema reads",
            format!("<RestoreRequest xmlns=\"{XMLNS}\"><Days>1</Days></RestoreRequest>"),
        ),
    ];
    for (case, document) in rows {
        let refused = send(
            &router,
            "POST",
            &format!("/{name}/{key}?restore"),
            &[],
            &document,
        )
        .await;
        assert_refused(
            case,
            &refused,
            403,
            INVALID_OBJECT_STATE_CODE,
            RESTORE_NOT_ALLOWED_MESSAGE,
        );
        assert_eq!(
            refused.element("StorageClass").as_deref(),
            Some("STANDARD"),
            "case {case:?}: the refusal must name the class the object is in, got {:?} in {:?}",
            refused.element("StorageClass"),
            text(&refused)
        );
    }
}

/// RULE: a document the published schema CAN read, sent against a resource every precondition
/// admits, is served — the refusals above stand in front of the operation and change nothing
/// about the call they admit.
#[tokio::test]
async fn the_refusals_ahead_of_the_document_admit_the_calls_they_do_not_refuse() {
    let router = router();
    let name = "ahead-admitted";
    create_bucket(&router, name, None, None).await;
    versioning_enabled(&router, name).await;

    let role = "arn:aws:iam::000000000000:role/replication";
    let destination = "ahead-admitted-destination";
    create_bucket(&router, destination, None, None).await;
    versioning_enabled(&router, destination).await;
    let served = send(
        &router,
        "PUT",
        &format!("/{name}?replication"),
        &[],
        &format!(
            "<ReplicationConfiguration xmlns=\"{XMLNS}\"><Role>{role}</Role>\
             <Rule><ID>r</ID><Prefix></Prefix><Status>Enabled</Status>\
             <Destination><Bucket>arn:aws:s3:::{destination}</Bucket></Destination></Rule>\
             </ReplicationConfiguration>"
        ),
    )
    .await;
    assert_eq!(
        served.status,
        200,
        "a replication configuration every precondition admits must be served, got {} with \
         body {:?}",
        served.status,
        text(&served)
    );

    // And the read reports the rule that was set, so the wrapper in front of the operation
    // admitted the call rather than swallowing it.
    let read = send(&router, "GET", &format!("/{name}?replication"), &[], "").await;
    assert_eq!(
        read.status,
        200,
        "the configuration must read back, got {} with body {:?}",
        read.status,
        text(&read)
    );
    assert!(
        text(&read).contains(&format!("arn:aws:s3:::{destination}")),
        "the stored configuration must name the destination it was set with, got {:?}",
        text(&read)
    );
}

/// RULE: a document the published schema CAN read leaves the call to the operation, which
/// judges it in its OWN order — so a refusal the handler puts ahead of the resource it
/// addresses, the expected bucket owner among them, is still what such a request earns. The
/// refusals above stand in front of a document that did not read, and nothing else.
#[tokio::test]
async fn a_document_the_schema_reads_keeps_the_handlers_own_order() {
    let router = router();
    let name = "ahead-handler-order";
    bucket(&router, name).await;
    let key = "standard.bin";
    put_object(&router, name, key, PAYLOAD, &[]).await;
    create_bucket(&router, "ahead-handler-order-replication", None, None).await;

    // An account that owns nothing here, which is what `x-amz-expected-bucket-owner` is judged
    // against: "if the account ID that you provide doesn't match the actual owner of the
    // bucket, the request fails with the HTTP status code 403 Forbidden (access denied)".
    let not_the_owner = [("x-amz-expected-bucket-owner", "000000000001")];
    let role = "arn:aws:iam::000000000000:role/replication";
    // The rows differ along the operation and the precondition the judge would otherwise have
    // answered: a restore of an object whose storage class bars one, and a replication
    // configuration on a bucket whose versioning is off. Each carries a document the schema
    // reads, so each is answered about the OWNER — the refusal the handler makes first — and
    // neither discloses the object's class or the bucket's versioning state.
    let rows: [(&str, &str, String, String); 2] = [
        (
            "a restore of a STANDARD object",
            "POST",
            format!("/{name}/{key}?restore"),
            format!("<RestoreRequest xmlns=\"{XMLNS}\"><Days>1</Days></RestoreRequest>"),
        ),
        (
            "a replication configuration on an unversioned bucket",
            "PUT",
            "/ahead-handler-order-replication?replication".to_string(),
            format!(
                "<ReplicationConfiguration xmlns=\"{XMLNS}\"><Role>{role}</Role>\
                 <Rule><ID>r</ID><Prefix></Prefix><Status>Enabled</Status>\
                 <Destination><Bucket>arn:aws:s3:::elsewhere</Bucket></Destination></Rule>\
                 </ReplicationConfiguration>"
            ),
        ),
    ];
    for (case, method, target, document) in rows {
        let refused = send(&router, method, &target, &not_the_owner, &document).await;
        assert_refused(case, &refused, 403, "AccessDenied", "Access Denied");
        for disclosed in ["STANDARD", "Versioning"] {
            assert!(
                !text(&refused).contains(disclosed),
                "case {case:?}: the owner refusal must disclose nothing about the resource's \
                 state, got {disclosed:?} in {:?}",
                text(&refused)
            );
        }
    }
}

/// Turn versioning on for `bucket`, which is what a replication configuration requires of both
/// of its ends.
async fn versioning_enabled(router: &MultiServiceRouter, bucket: &str) {
    let answer = send(
        router,
        "PUT",
        &format!("/{bucket}?versioning"),
        &[],
        &format!("<VersioningConfiguration xmlns=\"{XMLNS}\"><Status>Enabled</Status></VersioningConfiguration>"),
    )
    .await;
    assert_eq!(
        answer.status,
        200,
        "versioning must be enabled on {bucket:?} first, got {} with body {:?}",
        answer.status,
        text(&answer)
    );
}
