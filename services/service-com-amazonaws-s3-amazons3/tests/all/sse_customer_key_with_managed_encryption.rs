// SPDX-License-Identifier: CC0-1.0

//! A write that supplies its OWN encryption key and also asks for an S3-MANAGED encryption
//! algorithm, over the wire.
//!
//! RULE: the two are alternatives — "the x-amz-server-side-encryption header is not supported
//! with SSE-C" (`PutObjectRequest$SSECustomerAlgorithm`) — so a request carrying both names no
//! one encryption the object could be stored under, and S3 refuses it HTTP 400
//! `InvalidArgument`, whichever algorithm the managed header names and whichever write carries
//! the pair: with the fixed sentence [`INCOMPATIBLE_MESSAGE`], echoing the algorithm asked for,
//! where the request NAMED one, and with [`SEVERAL_METHODS_MESSAGE`], echoing nothing, where
//! S3-managed encryption is named by the KMS KEY instead of by that header. Nothing is stored:
//! no object at the key, and no upload for an initiation refused this way.
//!
//! The rows differ along what the rule generalises over: WHICH write names the pair — the
//! three operations that model both member families
//! (`smithy_query(query="operation",operation="PutObject,CopyObject,CreateMultipartUpload")`
//! binds `SSECustomerAlgorithm`/`SSECustomerKey`/`SSECustomerKeyMD5` and
//! `ServerSideEncryption` on each) — and WHICH algorithm the managed header names, over every
//! value the `ServerSideEncryption` enum publishes rather than the one a recorded call used.
//! Each write's boundary row carries the SAME customer key with no managed header at all, and
//! is served: the refusal is of the COMBINATION and not of the key.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the wire
//! answer a client branches on: the status, the `<Code>`, the `<Message>`, the SSE-C members
//! the served write reports back, and what the store holds afterwards.
//!
//! The member table in [`super::object_customer_key_encryption`] carries one row for this
//! combination on `PutObject` and pins its `<Code>` beside the other SSE-C member refusals;
//! this suite is the table of the RULE — every write that can name the pair, every algorithm
//! it can name, and the sentence — so a later reader needs no third copy.

use service_com_amazonaws_s3_amazons3::ops::types::SERVER_SIDE_ENCRYPTION_VALUES;
use smithy_server_runtime::MultiServiceRouter;

use super::bucket_lifecycle::{router, send, Answer};
use super::kms_key_references::{copy_object, create_multipart_upload};
use super::object_and_tagging_roundtrip::{get_object, put_object, text};
use super::object_customer_key_encryption::{
    borrowed, bucket_permitting_customer_keys, customer_key, key_digest, presenting,
};

/// The header a request asks for an S3-managed encryption algorithm in
/// (`PutObjectRequest$ServerSideEncryption`), and the one it names the KMS KEY such a write is
/// performed under in (`PutObjectRequest$SSEKMSKeyId`).
const SSE_HEADER: &str = "x-amz-server-side-encryption";
const KMS_KEY_HEADER: &str = "x-amz-server-side-encryption-aws-kms-key-id";

/// A KMS key reference of the form a caller names one by ("you can specify the key ID, key
/// alias, or the Amazon Resource Name (ARN) of the KMS key",
/// `PutObjectRequest$SSEKMSKeyId`): the alias of this account's Amazon S3 managed key, which
/// every account has.
const KMS_KEY: &str = "alias/aws/s3";

/// The two SSE-C members a served write reports back (`PutObjectOutput$SSECustomerAlgorithm`
/// and `$SSECustomerKeyMD5`), and the one algorithm a customer key is presented under:
/// "`AES256` is the only supported value" (`PutObjectRequest$SSECustomerAlgorithm`).
const ALGORITHM_HEADER: &str = "x-amz-server-side-encryption-customer-algorithm";
const KEY_MD5_HEADER: &str = "x-amz-server-side-encryption-customer-key-md5";
const ALGORITHM: &str = "AES256";

/// The code and the sentences such a request is refused with, spelled out here rather than read
/// from the crate so this suite pins the wording a client branches on. Fixed text: neither names
/// the header, the algorithm, or any other value the request carried — what the request named
/// travels in the `<ArgumentValue>` beside the sentence, where there is one.
const INVALID_ARGUMENT: &str = "InvalidArgument";
const INCOMPATIBLE_MESSAGE: &str = "Server Side Encryption with Customer provided key is \
                                    incompatible with the encryption method specified";
const SEVERAL_METHODS_MESSAGE: &str =
    "Multiple server side encryption methods are specified, only one method is allowed";

/// The header every refusal of a request's server-side-encryption parameters names in its
/// `<ArgumentName>`.
const ENCRYPTION_ARGUMENT: &str = "x-amz-server-side-encryption";

/// The bytes every write in this suite carries, and the source object a copy reads.
const BODY: &[u8] = b"the written bytes";
const SOURCE_KEY: &str = "origin/source.txt";

/// Which write names the pair of encryption asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Write {
    /// `PutObject`.
    Put,
    /// `CopyObject`, whose destination object is the one the pair is named for.
    Copy,
    /// `CreateMultipartUpload`, which settles the encryption every part is stored under.
    Initiate,
}

impl Write {
    /// The bucket this write's rows act in, so no write can see another's objects.
    fn bucket(self) -> &'static str {
        match self {
            Self::Put => "sse-c-with-managed-put",
            Self::Copy => "sse-c-with-managed-copy",
            Self::Initiate => "sse-c-with-managed-initiate",
        }
    }
}

/// One way a write asks for S3-MANAGED encryption beside the key it brought: the headers it
/// carries, the sentence that combination is refused with, and the `<ArgumentValue>` the
/// document echoes beside it.
type ManagedAsk<'a> = (Vec<(&'a str, &'a str)>, &'a str, Option<&'a str>);

/// Send the write `write` at `key` carrying `headers`.
async fn write_object(
    router: &MultiServiceRouter,
    write: Write,
    key: &str,
    headers: &[(&str, &str)],
) -> Answer {
    let bucket = write.bucket();
    match write {
        Write::Put => put_object(router, bucket, key, BODY, headers).await,
        Write::Copy => {
            copy_object(router, bucket, key, &format!("{bucket}/{SOURCE_KEY}"), headers).await
        }
        Write::Initiate => create_multipart_upload(router, bucket, key, headers).await,
    }
}

/// The upload ids the bucket of `write` holds — `ListMultipartUploads`, which is how an
/// initiation is read back.
async fn uploads_in(router: &MultiServiceRouter, write: Write) -> Vec<String> {
    let listed = send(
        router,
        "GET",
        &format!("/{}?uploads", write.bucket()),
        &[],
        "",
    )
    .await;
    assert_eq!(
        listed.status, 200,
        "{write:?}: listing the uploads must answer HTTP 200, got {} with body {:?}",
        listed.status,
        text(&listed)
    );
    listed.elements("UploadId")
}

/// RULE: a write naming both a customer-provided key and S3-managed encryption is refused 400
/// `InvalidArgument` with the sentence that combination publishes and stores nothing, while the
/// same key without any managed member is served.
#[tokio::test]
async fn a_customer_key_beside_a_managed_algorithm_is_refused_in_one_sentence() {
    let router = router();
    let key_material = customer_key(29);
    let digest = key_digest(&key_material);
    let sse_c = presenting(&key_material);

    for write in [Write::Put, Write::Copy, Write::Initiate] {
        bucket_permitting_customer_keys(&router, write.bucket()).await;
        // The source object every copy row reads, held in the clear: what the rows are about
        // is the DESTINATION's encryption asks.
        let staged = put_object(&router, write.bucket(), SOURCE_KEY, BODY, &[]).await;
        assert_eq!(
            staged.status, 200,
            "{write:?}: the source object must be written first, got {} with body {:?}",
            staged.status,
            text(&staged)
        );

        // Every algorithm the managed header can name, so the rows span the published enum
        // rather than one recorded value — and the KMS KEY, which names that encryption without
        // naming the algorithm at all, so the rows span both ways of asking for it.
        let asks: Vec<ManagedAsk<'_>> = SERVER_SIDE_ENCRYPTION_VALUES
            .iter()
            .map(|algorithm| {
                (
                    vec![(SSE_HEADER, *algorithm)],
                    INCOMPATIBLE_MESSAGE,
                    Some(*algorithm),
                )
            })
            .chain([(
                vec![(KMS_KEY_HEADER, KMS_KEY)],
                SEVERAL_METHODS_MESSAGE,
                Some(""),
            )])
            .collect();
        for (index, (managed, message, value)) in asks.iter().enumerate() {
            let case = format!("{write:?} with {managed:?}");
            let key = format!("refused/{index}.txt");
            let headers = [borrowed(&sse_c), managed.clone()].concat();
            let refused = write_object(&router, write, &key, &headers).await;
            assert_eq!(
                (
                    refused.status,
                    refused.error_code(),
                    refused.error_message()
                ),
                (400, INVALID_ARGUMENT.to_string(), message.to_string()),
                "case {case:?}: expected the published refusal of the combination, got {} with \
                 body {:?}",
                refused.status,
                text(&refused)
            );
            // The document names the header the caller has to change, and echoes what the
            // request asked S3 to encrypt with — never the key it brought, nor the digest of it.
            assert_eq!(
                (
                    refused.element("ArgumentName").as_deref(),
                    refused.element("ArgumentValue").as_deref()
                ),
                (Some(ENCRYPTION_ARGUMENT), *value),
                "case {case:?}: expected the refusal to name {ENCRYPTION_ARGUMENT} and echo \
                 {value:?}, got body {:?}",
                text(&refused)
            );

            // And the refused write stored nothing: no object at the key it addressed, and no
            // upload for an initiation.
            let absent = get_object(
                &router,
                write.bucket(),
                &key,
                "",
                &borrowed(&sse_c),
            )
            .await;
            assert_eq!(
                absent.status, 404,
                "case {case:?}: a refused write must store nothing, got {} with body {:?}",
                absent.status,
                text(&absent)
            );
        }
        assert_eq!(
            uploads_in(&router, write).await,
            Vec::<String>::new(),
            "{write:?}: a refused initiation must leave no upload"
        );

        // The boundary: the same key with no managed header at all is served, and reports the
        // key it stored the object under.
        let served_key = "served/accepted.txt";
        let served = write_object(&router, write, served_key, &borrowed(&sse_c)).await;
        assert_eq!(
            (
                served.status,
                served.header(ALGORITHM_HEADER),
                served.header(KEY_MD5_HEADER)
            ),
            (200, Some(ALGORITHM.to_string()), Some(digest.clone())),
            "{write:?}: the same key without a managed header must be served, got {} with body \
             {:?}",
            served.status,
            text(&served)
        );
        match write {
            // A served write of an object is read back through `GetObject` presenting that
            // same key: the bytes it wrote, under the key it recorded.
            Write::Put | Write::Copy => {
                let read_back =
                    get_object(&router, write.bucket(), served_key, "", &borrowed(&sse_c)).await;
                assert_eq!(
                    (read_back.status, read_back.body.as_ref()),
                    (200, BODY),
                    "{write:?}: the object must read back with the key it was stored under, got \
                     {} with body {:?}",
                    read_back.status,
                    text(&read_back)
                );
                assert_eq!(
                    (
                        read_back.header(ALGORITHM_HEADER),
                        read_back.header(KEY_MD5_HEADER)
                    ),
                    (Some(ALGORITHM.to_string()), Some(digest.clone())),
                    "{write:?}: the read must report the key the object is sealed under, got {:?}",
                    (
                        read_back.header(ALGORITHM_HEADER),
                        read_back.header(KEY_MD5_HEADER)
                    )
                );
            }
            // A served initiation is read back through `ListMultipartUploads`: the upload the
            // refused initiations never made.
            Write::Initiate => {
                let held = uploads_in(&router, write).await;
                assert_eq!(
                    held.len(),
                    1,
                    "{write:?}: the served initiation must leave exactly one upload, got {held:?}"
                );
            }
        }
    }
}
