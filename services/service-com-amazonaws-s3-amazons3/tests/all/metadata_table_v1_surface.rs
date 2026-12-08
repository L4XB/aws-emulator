// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for what the V1 S3 Metadata TABLE surface does to the bucket it
//! addresses: nothing.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the
//! wire behaviour (the answer, and the V2 configuration afterwards) rather than any handler's
//! internals.
//!
//! The V1 metadata-table operations — `CreateBucketMetadataTableConfiguration`,
//! `GetBucketMetadataTableConfiguration` and `DeleteBucketMetadataTableConfiguration` — are
//! SUPERSEDED: "make sure that you update your processes to use the new V2 API operations
//! (CreateBucketMetadataConfiguration, GetBucketMetadataConfiguration, and
//! DeleteBucketMetadataConfiguration) instead of the V1 API operations" (each V1 operation's
//! own documentation), and AWS refuses a call on that surface rather than serving it. What
//! this suite pins:
//!
//! 1. no V1 call is SERVED — each is answered a client error, so no caller can believe a V1
//!    configuration was created, reported or removed;
//! 2. each address earns its own refusal: over a V2 configuration the refusal their own
//!    documentation publishes — "if you try to use the V1
//!    GetBucketMetadataTableConfiguration API operation with V2 configurations, you will
//!    receive an HTTP 405 Method Not Allowed error", which is
//!    [`V1_METADATA_APIS_NOT_ALLOWED_CODE`] at [`V1_METADATA_APIS_NOT_ALLOWED_STATUS`]; on a
//!    bucket carrying no configuration the metadata configuration's own not-there condition,
//!    worded where the V2 read words it; and on a name no bucket is held under the
//!    service-wide 404 — each for the two V1 calls that are implemented, the V1 CREATE
//!    answering the scaffold's code anywhere but over a V2 configuration, because settling a
//!    V1 configuration is unwritten;
//! 3. a V1 call leaves the bucket's V2 metadata configuration exactly as it was — the V2
//!    surface (`?metadataConfiguration`) is a different subresource and the V1 address must
//!    not touch it, whether the bucket carries a configuration or none.
//!
//! The rows differ along the operation (and so along the method and the payload), and along
//! the bucket the call addresses: one this emulator holds, one it holds nothing under, and one
//! carrying a V2 configuration of its own.

use service_com_amazonaws_s3_amazons3::state::{
    METADATA_CONFIGURATION_NOT_FOUND_CODE, METADATA_CONFIGURATION_NOT_FOUND_MESSAGE,
    METADATA_CONFIGURATION_NOT_FOUND_STATUS, NO_SUCH_BUCKET_CODE,
    V1_METADATA_APIS_NOT_ALLOWED_CODE, V1_METADATA_APIS_NOT_ALLOWED_STATUS,
};
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send, Answer};
use super::object_and_tagging_roundtrip::{bucket, text};

/// What the V1 surface answers at one address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answered {
    /// The bucket carries a V2 configuration: the published 405.
    V1NotAllowed,
    /// The bucket carries no metadata configuration at all.
    NoConfiguration,
    /// This emulator holds no bucket of that name.
    NoBucket,
}

/// The V1 operation that is still a scaffold: settling a V1 configuration is unwritten, so on a
/// bucket carrying none it answers the scaffold's code.
const V1_CREATE: &str = "CreateBucketMetadataTableConfiguration";

/// The code the scaffold channel answers an operation nobody has written yet with.
const NOT_IMPLEMENTED_CODE: &str = "NotImplemented";

/// The subresource every V1 metadata-table operation is bound at
/// (`smithy_query(query="operation",operation="CreateBucketMetadataTableConfiguration")`
/// reports `http {method: "POST", uri: "/{Bucket}?metadataTable"}`, and the read and the
/// delete the same uri under `GET` and `DELETE`).
const V1_SUBRESOURCE: &str = "metadataTable";

/// The subresource the V2 surface is bound at
/// (`smithy_query(query="operation",operation="GetBucketMetadataConfiguration")` reports
/// `GET /{Bucket}?metadataConfiguration`) — a different address, which is why a V1 call must
/// leave it alone.
const V2_SUBRESOURCE: &str = "metadataConfiguration";

/// The V1 create's payload: its `MetadataTableConfiguration` is a REQUIRED `@httpPayload`,
/// and its destination's two members are required too, so the document has to be complete
/// for the call to reach the surface at all rather than being refused for its body.
fn v1_create_payload() -> String {
    "<MetadataTableConfiguration>\
     <S3TablesDestination>\
     <TableBucketArn>arn:aws:s3tables:us-east-1:000000000000:bucket/metadata-destination\
     </TableBucketArn>\
     <TableName>ledger_metadata</TableName>\
     </S3TablesDestination>\
     </MetadataTableConfiguration>"
        .to_string()
}

/// The V2 create's payload: a journal-table configuration, the shape
/// `CreateBucketMetadataConfiguration` takes.
fn v2_create_payload() -> String {
    "<MetadataConfiguration>\
     <JournalTableConfiguration>\
     <RecordExpiration><Expiration>ENABLED</Expiration><Days>7</Days></RecordExpiration>\
     </JournalTableConfiguration>\
     </MetadataConfiguration>"
        .to_string()
}

/// One call on the V1 surface: the method the operation is bound to and the body it carries.
struct Call {
    operation: &'static str,
    method: &'static str,
    body: String,
}

/// The three operations of the surface, each as the model binds it.
fn calls() -> Vec<Call> {
    vec![
        Call {
            operation: "CreateBucketMetadataTableConfiguration",
            method: "POST",
            body: v1_create_payload(),
        },
        Call {
            operation: "GetBucketMetadataTableConfiguration",
            method: "GET",
            body: String::new(),
        },
        Call {
            operation: "DeleteBucketMetadataTableConfiguration",
            method: "DELETE",
            body: String::new(),
        },
    ]
}

/// The V1 call `call` addressed to `name`.
async fn v1_call(router: &MultiServiceRouter, call: &Call, name: &str) -> Answer {
    send(
        router,
        call.method,
        &format!("/{name}?{V1_SUBRESOURCE}"),
        &[],
        &call.body,
    )
    .await
}

/// `GET /<bucket>?metadataConfiguration` — the V2 read, which is what says whether a V1 call
/// changed anything. Answered as the (status, error code or reported state) pair, since every
/// answer of this service also carries the correlation ids it mints per request.
async fn v2_state(router: &MultiServiceRouter, name: &str) -> (u16, String) {
    let read = send(
        router,
        "GET",
        &format!("/{name}?{V2_SUBRESOURCE}"),
        &[],
        "",
    )
    .await;
    let reported = match read.status {
        200 => read
            .element("MetadataConfigurationResult")
            .or_else(|| read.element("JournalTableConfigurationResult"))
            .unwrap_or_else(|| text(&read)),
        _ => read.error_code(),
    };
    (read.status, reported)
}

/// RULE: no call on the V1 surface is served, the three answer the published 405 over a V2
/// configuration, and none of them disturbs the bucket's V2 metadata configuration.
#[tokio::test]
async fn no_v1_metadata_table_call_is_served_and_none_touches_the_v2_configuration() {
    let router = router();
    let held = "metadata-table-v1-held";
    bucket(&router, held).await;
    // A bucket carrying a V2 configuration of its own, so the invariant is asserted both
    // where there is a configuration to disturb and where there is none.
    let configured = "metadata-table-v1-configured";
    bucket(&router, configured).await;
    let created = send(
        &router,
        "POST",
        &format!("/{configured}?{V2_SUBRESOURCE}"),
        &[],
        &v2_create_payload(),
    )
    .await;
    assert!(
        (200..300).contains(&created.status),
        "the V2 configuration of {configured:?} must be created first, got {} with body {:?}",
        created.status,
        text(&created)
    );

    // (the address, the bucket name, what the V1 surface answers there). A bucket carrying a
    // V2 configuration earns the published 405 from each of the three calls; a bucket this
    // emulator holds that carries NO configuration earns the not-there condition of the
    // metadata configuration from the two V1 calls that are implemented, while the V1 CREATE
    // — settling a V1 configuration, which is unwritten — keeps the scaffold's 501 there.
    let addresses: [(&str, &str, Answered); 3] = [
        (
            "a bucket this emulator holds",
            held,
            Answered::NoConfiguration,
        ),
        (
            "a bucket carrying a V2 configuration",
            configured,
            Answered::V1NotAllowed,
        ),
        (
            "a name no bucket is held under",
            "metadata-table-v1-absent",
            Answered::NoBucket,
        ),
    ];

    for call in calls() {
        for (addressed, name, answers) in addresses {
            let case = format!("{} against {addressed}", call.operation);
            let before = v2_state(&router, name).await;
            let answered = v1_call(&router, &call, name).await;
            let body = text(&answered);

            // 1. Not served: a client error, so nothing can be read as a V1 configuration
            //    created, reported or removed.
            assert!(
                (400..600).contains(&answered.status),
                "case {case:?}: a V1 call must not be served, got {} with body {body:?}",
                answered.status
            );
            // 2. The refusal that address earns, for every V1 call that answers it.
            match answers {
                // Over a V2 configuration: the published refusal, the same one whichever of
                // the three a client calls.
                Answered::V1NotAllowed => assert_eq!(
                    (answered.status, answered.error_code()),
                    (
                        V1_METADATA_APIS_NOT_ALLOWED_STATUS,
                        V1_METADATA_APIS_NOT_ALLOWED_CODE.to_string()
                    ),
                    "case {case:?}: expected the published V1 refusal, got {:?} in body \
                     {body:?}",
                    (answered.status, answered.error_code())
                ),
                // On a bucket carrying none: the metadata configuration's own not-there
                // condition, worded where the V2 read words it — for the two V1 calls that
                // are implemented. The V1 create is still a scaffold there.
                Answered::NoConfiguration if call.operation != V1_CREATE => assert_eq!(
                    (
                        answered.status,
                        answered.error_code(),
                        answered.error_message()
                    ),
                    (
                        METADATA_CONFIGURATION_NOT_FOUND_STATUS,
                        METADATA_CONFIGURATION_NOT_FOUND_CODE.to_string(),
                        METADATA_CONFIGURATION_NOT_FOUND_MESSAGE.to_string()
                    ),
                    "case {case:?}: expected the metadata configuration's not-there \
                     condition, got {:?} in body {body:?}",
                    (
                        answered.status,
                        answered.error_code(),
                        answered.error_message()
                    )
                ),
                Answered::NoConfiguration => assert_eq!(
                    answered.error_code(),
                    NOT_IMPLEMENTED_CODE,
                    "case {case:?}: settling a V1 configuration is unwritten, so the scaffold's \
                     {NOT_IMPLEMENTED_CODE} is what it answers, got {:?} in body {body:?}",
                    answered.error_code()
                ),
                // No bucket at all: the service-wide 404, for the two V1 calls that are
                // implemented; the V1 create is still a scaffold there too.
                Answered::NoBucket if call.operation != V1_CREATE => assert_eq!(
                    (answered.status, answered.error_code()),
                    (404, NO_SUCH_BUCKET_CODE.to_string()),
                    "case {case:?}: expected the bucket's own 404, got {:?} in body {body:?}",
                    (answered.status, answered.error_code())
                ),
                Answered::NoBucket => assert_eq!(
                    answered.error_code(),
                    NOT_IMPLEMENTED_CODE,
                    "case {case:?}: settling a V1 configuration is unwritten, so the scaffold's \
                     {NOT_IMPLEMENTED_CODE} is what it answers, got {:?} in body {body:?}",
                    answered.error_code()
                ),
            }
            // 3. The V2 configuration is exactly what it was.
            let after = v2_state(&router, name).await;
            assert_eq!(
                after, before,
                "case {case:?}: a V1 call must leave the V2 configuration alone, expected \
                 {before:?}, got {after:?}"
            );
        }
    }
}
