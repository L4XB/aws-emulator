// SPDX-License-Identifier: CC0-1.0

//! A RUNNING handler's own MANAGED TRANSFER of an object through the AWS SDK, end to end over
//! the wire: Lambda, Amazon S3, IAM and the token service on ONE engine, a `python3.x` function
//! whose code does `import boto3` and moves an object with `upload_fileobj` /
//! `download_fileobj`, and the bucket and the stored object read back with S3's own operations.
//!
//! The rule pinned here: a function's `MemorySize` is "the amount of memory available to the
//! function at runtime" (`smithy_query(query="shape", shape="MemorySize")`: `@range(min: 128,
//! max: 32768)`) — a ceiling on what the run HOLDS at an instant, not on the total it moves — so
//! a handler that streams an object through the SDK's chunk buffer completes however much larger
//! the object is than one chunk, and `Invoke` answers HTTP 200 with the handler's own JSON and
//! NO `FunctionError`. What the transfer DOES is the configured transfer's own: an object inside
//! the threshold is sent as one `PutObject`, and one over it as the parts of a multipart upload
//! of `multipart_chunksize` each — so the stored object carries a composite entity tag whose
//! suffix is that part count, and the bytes read back are the bytes sent.
//!
//! The rows differ along what the rule generalises over: the size of the object moved, the chunk
//! size and threshold the transfer is configured with, and therefore how many calls the transfer
//! makes — one `PutObject`, two parts, three parts — with the recorded nine-mebibyte transfer at
//! the SDK's own default chunk among them. Every chunk a row configures is at least the five
//! mebibytes S3 requires of every part but the last ("there is no minimum size limit on the last
//! part of your multipart upload", Amazon S3 User Guide, *Amazon S3 multipart upload limits*), so
//! what a row varies is the transfer and never whether S3 accepts the parts it makes.

use serde_json::{json, Value};

use crate::handler_s3_object_access::Emulator;
use crate::invoke_request_id::one_invocation_stream_at_a_time;

/// The bucket every row transfers into.
const BUCKET: &str = "handler-managed-transfer";

/// The execution role the function runs as.
const ROLE: &str = "handler-managed-transfer-role";

/// The function every row invokes.
const FUNCTION: &str = "handler-managed-transfer";

/// The `MemorySize` the function is configured with, in MB: the size the report's own handler
/// carries, and one every row's object exceeds in total.
const MEMORY_SIZE_MB: u32 = 256;

/// The `Timeout` the function is configured with, in seconds.
///
/// Generous, and well inside the range the model allows the member
/// (`smithy_query(query="shape", shape="Timeout")`: `@range(min: 1, max: 5400)`): a row is about
/// the memory the transfer holds and never about how fast this host moves the bytes, and the
/// suites of this target share the emulator's run slots.
const TIMEOUT_SECONDS: u32 = 240;

/// One mebibyte, the unit the rows state their sizes in.
const MEBIBYTE: u64 = 1024 * 1024;

/// The chunk size and threshold `boto3.s3.transfer.TransferConfig` carries by default — "8 MB"
/// for both `multipart_threshold` and `multipart_chunksize` — which is what the rows that state
/// no size of their own run with.
const DEFAULT_CHUNK_MIB: u64 = 8;

/// The smallest part S3 accepts in a multipart upload, in mebibytes ("Part size: 5 MiB to 5
/// GiB. There is no minimum size limit on the last part of your multipart upload", Amazon S3
/// User Guide, *Amazon S3 multipart upload limits*), which is therefore the smallest chunk a row
/// may configure.
const SMALLEST_PART_MIB: u64 = 5;

/// The repeating pattern the handler builds its payload from. ASCII, so the bytes this suite
/// reads back out of S3 are comparable as text.
const PATTERN: &str = "0123456789abcdef";

/// A grant of every S3 action on this suite's bucket: which action authorizes which multipart
/// call is another suite's subject, so nothing here turns on the scope of the grant.
fn policy() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": "s3:*",
            "Resource": [
                format!("arn:aws:s3:::{BUCKET}"),
                format!("arn:aws:s3:::{BUCKET}/*"),
            ],
        }],
    })
    .to_string()
}

/// The handler: it builds `size` bytes in memory, sends them with `upload_fileobj`, reads them
/// back with `download_fileobj` into a buffer of its own, and reports the digest of each side
/// and the length it received — so the invocation's payload IS what the managed transfer moved.
const TRANSFER_SOURCE: &str = r#"
import hashlib
import io

import boto3
from boto3.s3.transfer import TransferConfig


def lambda_handler(event, context):
    size = int(event["size"])
    pattern = event["pattern"].encode("ascii")
    data = (pattern * (size // len(pattern) + 1))[:size]
    client = boto3.client("s3")
    config = None
    chunk = event.get("chunk")
    if chunk is not None:
        config = TransferConfig(
            multipart_threshold=int(chunk), multipart_chunksize=int(chunk)
        )
    client.upload_fileobj(io.BytesIO(data), event["bucket"], event["key"], Config=config)
    received = io.BytesIO()
    client.download_fileobj(event["bucket"], event["key"], received, Config=config)
    back = received.getvalue()
    return {
        "sent": hashlib.sha256(data).hexdigest(),
        "received": hashlib.sha256(back).hexdigest(),
        "size": len(back),
    }
"#;

/// One row: the case, the object's size, the chunk the transfer is configured with (none for the
/// SDK's own default), and how many parts the object is therefore assembled from.
struct Row {
    case: &'static str,
    key: &'static str,
    size_mib: u64,
    chunk_mib: Option<u64>,
    parts: u64,
}

/// RULE: a handler's managed transfer of an object larger than one chunk completes inside its
/// function's `MemorySize` — `Invoke` answers 200 with no `FunctionError` — and what it stored
/// is the object it sent, assembled from as many parts as the configured chunk size makes.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_handlers_managed_transfer_moves_an_object_larger_than_its_chunk() {
    let _stream = one_invocation_stream_at_a_time().await;
    let rows: &[Row] = &[
        Row {
            case: "an object inside the default threshold, sent as one PutObject",
            key: "xfer/one-shot.bin",
            size_mib: 1,
            chunk_mib: None,
            parts: 1,
        },
        Row {
            case: "an object of two chunks at the smallest part S3 takes",
            key: "xfer/two-parts.bin",
            size_mib: SMALLEST_PART_MIB + 1,
            chunk_mib: Some(SMALLEST_PART_MIB),
            parts: 2,
        },
        Row {
            case: "nine mebibytes at the SDK's own default chunk, sent as two parts",
            key: "xfer/default-chunk.bin",
            size_mib: DEFAULT_CHUNK_MIB + 1,
            chunk_mib: None,
            parts: 2,
        },
        Row {
            case: "an object of three chunks, sent as a three-part multipart upload",
            key: "xfer/three-parts.bin",
            size_mib: 2 * SMALLEST_PART_MIB + 1,
            chunk_mib: Some(SMALLEST_PART_MIB),
            parts: 3,
        },
    ];
    let emulator = Emulator::new();
    let case = "the managed-transfer function";
    let role = emulator.execution_role(case, ROLE, Some(&policy())).await;
    emulator.s3_ok(case, "PUT", &format!("/{BUCKET}"), &[]).await;
    emulator
        .configured_function(
            case,
            FUNCTION,
            &role,
            TRANSFER_SOURCE,
            MEMORY_SIZE_MB,
            TIMEOUT_SECONDS,
        )
        .await;

    for row in rows {
        let size = row.size_mib * MEBIBYTE;
        let mut event = json!({
            "bucket": BUCKET,
            "key": row.key,
            "size": size,
            "pattern": PATTERN,
        });
        if let Some(chunk) = row.chunk_mib {
            event["chunk"] = json!(chunk * MEBIBYTE);
        }
        let (failure, payload) = emulator.invoke(row.case, FUNCTION, &event).await;
        assert_eq!(
            failure, None,
            "case {:?}: a transfer of {} MiB through a {} MB function holds one chunk at a \
             time, so the run completes, got {failure:?} with {payload}",
            row.case, row.size_mib, MEMORY_SIZE_MB
        );
        let sent = payload.get("sent").and_then(Value::as_str);
        let received = payload.get("received").and_then(Value::as_str);
        assert!(
            sent.is_some() && sent == received,
            "case {:?}: the bytes read back must digest to the bytes sent, got {payload}",
            row.case
        );
        assert_eq!(
            payload.get("size").and_then(Value::as_u64),
            Some(size),
            "case {:?}: expected the whole object back, got {payload}",
            row.case
        );

        // What the TRANSFER did, read off the stored object: its length, and the part count its
        // entity tag ends in for an object a multipart upload assembled.
        let listed = emulator
            .s3_ok(
                row.case,
                "GET",
                &format!("/{BUCKET}?list-type=2&prefix={}", row.key),
                &[],
            )
            .await;
        assert_eq!(
            element(&listed, "Size"),
            Some(size.to_string()),
            "case {:?}: expected S3 to report {size} bytes stored, got {listed}",
            row.case
        );
        let etag = element(&listed, "ETag").unwrap_or_default();
        assert_eq!(
            part_count(&etag),
            row.parts,
            "case {:?}: expected an entity tag of {} part(s), got {etag:?}",
            row.case,
            row.parts
        );

        // And the bytes themselves, read back through S3's own GetObject.
        let served = emulator
            .s3_ok(row.case, "GET", &format!("/{BUCKET}/{}", row.key), &[])
            .await;
        let expected = expected_body(size);
        assert!(
            served == expected,
            "case {:?}: expected the {size} bytes the transfer sent, got {} bytes starting {:?}",
            row.case,
            served.len(),
            served.chars().take(32).collect::<String>()
        );
    }
}

/// The bytes the handler builds for an object of `size`: the pattern repeated and cut to length,
/// which is what this suite compares the stored object against.
fn expected_body(size: u64) -> String {
    let length = usize::try_from(size).expect("the row's size fits this host");
    PATTERN
        .chars()
        .cycle()
        .take(length)
        .collect::<String>()
}

/// The text of the first `<name>` element of an S3 XML document, with the entity references a
/// quoted entity tag carries decoded.
fn element(document: &str, name: &str) -> Option<String> {
    let opening = format!("<{name}>");
    let closing = format!("</{name}>");
    let start = document.find(&opening)? + opening.len();
    let end = document[start..].find(&closing)? + start;
    Some(document[start..end].replace("&quot;", "\""))
}

/// How many parts the entity tag `etag` says the object was assembled from: the count after the
/// dash of a composite tag, and one for a tag that carries none — "the ETag for an object
/// uploaded in a multipart upload ... ends with -<number of parts>".
fn part_count(etag: &str) -> u64 {
    etag.trim_matches('"')
        .rsplit_once('-')
        .and_then(|(_, count)| count.parse::<u64>().ok())
        .unwrap_or(1)
}
