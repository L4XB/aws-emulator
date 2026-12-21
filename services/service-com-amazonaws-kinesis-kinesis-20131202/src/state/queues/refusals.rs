// SPDX-License-Identifier: CC0-1.0

//! How every refusal a queue operation states is WORDED, and the values a queue is addressed
//! and identified by: one sentence per rule, built from the request and this account, so two
//! operations never word one refusal differently.

use super::*;

/// How long a record is in flight for a queue whose visibility timeout is
/// `visibility_timeout_seconds`.
pub fn visibility_timeout(visibility_timeout_seconds: i32) -> Duration {
    Duration::from_secs(u64::try_from(visibility_timeout_seconds).unwrap_or_default())
}

/// How an operation of the queue RECORD surface — the five batch operations and the two
/// receives, the ones that act on a queue's records — states that this account and region hold
/// no queue under the ARN the request named.
///
/// FIXED text: the sentence carries no part of the request and no part of this emulator's state
/// — neither the resource identifier the `QueueARN` named nor the account serving it — so a
/// queue that was never created, one whose removal has fallen due and one addressed in another
/// region, under another account or in another partition are all refused in the same words, and
/// the answer tells a caller nothing about what this account holds.
///
/// The queue CONTROL plane states the same miss in the sentence this service words a missing
/// resource of its own with ([`queue_not_found_message`]): what a refusal says is the recorded
/// answer of the operation it reached, and the two families answer differently.
pub const QUEUE_NOT_FOUND_MESSAGE: &str = "The specified queue does not exist.";

/// The resource identifier the `QueueARN` `identifier` carries — the segment after
/// `queue/`, which is what names the queue in a refusal that names one, since "the resource
/// identifier in the ARN is generated when the queue is created and is not derived from
/// QueueName" (`QueueDescription$QueueARN`) and the ARN is the only identifier a request
/// addresses a queue by.
pub fn queue_resource_in(identifier: &str) -> &str {
    identifier
        .rsplit_once('/')
        .map_or(identifier, |(_, resource)| resource)
}

/// How an operation of the queue CONTROL plane — the create, the reads, the update and the
/// delete — states that this account and region hold no queue under the ARN the request named,
/// worded the way this service words that error class for the other kinds of resource it holds
/// ([`channel_not_found_message`]). Built FROM the request and the account serving it.
///
/// The record surface answers its own, fixed sentence for the same miss
/// ([`QUEUE_NOT_FOUND_MESSAGE`]).
pub fn queue_not_found_message(identifier: &str) -> String {
    format!(
        "Queue {} under account {} not found.",
        queue_resource_in(identifier),
        ::engine::emulator_account_id()
    )
}

/// How a create refuses a name this account and region already hold a queue under: "The name
/// is scoped to the Amazon Web Services account and Region used by the request"
/// (`CreateQueueInput$QueueName`), which is the modelled "resource is not available for this
/// operation" refusal. Built FROM the request and this account.
pub fn queue_already_exists_message(queue_name: &str) -> String {
    format!(
        "Queue {queue_name} under account {} already exists.",
        ::engine::emulator_account_id()
    )
}

/// How an operation that needs a ready queue refuses one that is not ready yet: the rule
/// `ResourceInUseException` publishes ("The resource is not available for this operation. For
/// successful operation, the resource must be in the ACTIVE state"), worded the way this
/// service words that refusal for its other resources ([`channel_not_active_message`]) —
/// the queue named by the `QueueName` it is stored under, the account that holds it, and the
/// state it is in INSTEAD of `ACTIVE`.
pub fn queue_not_active_message(queue_name: &str, status: &str) -> String {
    format!(
        "Queue {queue_name} under account {} not {QUEUE_ACTIVE}, instead in state {status}.",
        ::engine::emulator_account_id()
    )
}

/// How a receive refuses a queue that is not delivering records: "A queue delivers records
/// while it is in the ACTIVE state" (`ReceiveQueueRecords`), and "A queue in the DELETING
/// state does not deliver records" (`DeleteQueue`). Built FROM the stored record, so the queue
/// and the state it is in name it.
pub fn queue_not_delivering_message(queue_name: &str, status: &str) -> String {
    format!(
        "Queue {queue_name} under account {} delivers records in state {QUEUE_ACTIVE}, \
         instead in state {status}.",
        ::engine::emulator_account_id()
    )
}

/// How a create refuses a queue this emulator has no room for: the ceilings
/// ([`MAX_QUEUES_PER_REGION`], [`MAX_QUEUES_TOTAL`]) are on what the store holds once the
/// request is served, so the refusal states what it already holds — the same sentence shape
/// the channel ceiling states ([`channel_ceiling_exceeded_message`]).
pub fn queue_ceiling_exceeded_message(held_in_region: usize, held: usize) -> String {
    format!(
        "this region holds {held_in_region} queues and this emulator {held}, and another \
         would exceed the {MAX_QUEUES_PER_REGION} queues one region and the \
         {MAX_QUEUES_TOTAL} queues this emulator may hold; delete one before creating another"
    )
}

/// How a create refuses a `StreamConfigurationList` naming more than one data stream: "The
/// list must contain exactly one entry, because a queue delivers records from a single data
/// stream" (`CreateQueueInput$StreamConfigurationList`). Built FROM the request, so the count
/// at fault names it.
pub fn one_stream_per_queue_message(requested: usize) -> String {
    format!(
        "StreamConfigurationList names {requested} data streams; the list must contain \
         exactly one entry, because a queue delivers records from a single data stream"
    )
}

/// How a create refuses an `AT_TIMESTAMP` starting position carrying no instant: the instant
/// "is required in that case" (`QueueStartingPosition$Timestamp`). FIXED text — it carries no
/// request- or state-derived value beyond the position type the rule is about.
pub const STARTING_POSITION_TIMESTAMP_REQUIRED_MESSAGE: &str =
    "StartingPosition.Timestamp is required with the AT_TIMESTAMP starting position type";

/// How a create refuses an instant on a starting position that takes none: "specifying it for
/// any other type returns a ValidationException" (`QueueStartingPosition$Timestamp`). Built
/// FROM the request, so the type at fault names it — the same sentence shape the other reader
/// of a position states ([`super::shard_reading`]).
pub fn starting_position_timestamp_unsupported_message(position_type: &str) -> String {
    format!(
        "StartingPosition.Timestamp can only be used with the \
         {QUEUE_STARTING_POSITION_AT_TIMESTAMP} starting position type, not with \
         {position_type}"
    )
}

/// How a create or an update refuses built-in dead-letter handling that names no receive
/// count: "If you specify it with a TargetType of BUILT_IN, you must also specify
/// MaxReceiveCount" (`QueueAttributes$DeadLetterConfiguration`). FIXED text — it carries no
/// request- or state-derived value.
pub const MAX_RECEIVE_COUNT_REQUIRED_MESSAGE: &str =
    "DeadLetterConfiguration.MaxReceiveCount is required when TargetType is BUILT_IN";

/// How a delete of a STREAM refuses one that still carries queues: "You must delete every
/// queue on a data stream before you can delete the stream, or switch it from on-demand to
/// provisioned capacity mode" (`DeleteQueue`) — a queue on a stream is a dependency of that
/// stream, so the queues have to go first. Built FROM the stored record and this account, the
/// same way the channel dependency is worded ([`stream_has_channels_message`]).
pub fn stream_has_queues_message(stream_name: &str) -> String {
    format!(
        "Stream {stream_name} under account {} cannot be deleted because it is associated \
         with one or more queues. Delete all associated queues before deleting the stream.",
        ::engine::emulator_account_id()
    )
}

/// How a capacity-mode change refuses a stream that still carries queues, which is the other
/// half of the same documented rule: queues are "supported only on data streams in on-demand
/// capacity mode" (`CreateQueue`), so a stream carrying one cannot be switched to the
/// provisioned mode until they are deleted.
pub fn stream_has_queues_for_mode_change_message(stream_name: &str) -> String {
    format!(
        "Stream {stream_name} under account {} cannot be switched to {} capacity mode \
         because it is associated with one or more queues. Delete all associated queues \
         before switching the capacity mode of the stream.",
        ::engine::emulator_account_id(),
        capacity_mode_prose(STREAM_MODE_PROVISIONED),
    )
}

/// How a batch entry of the DEAD-LETTER path states that the receipt handle it carried is not one
/// it can act on: a handle is issued per delivery, so one from a delivery that is over, one of
/// another queue and one the service never issued are alike not a handle this queue holds a record
/// under.
///
/// FIXED text, and it quotes no handle back: the value was not written as a handle at all, so
/// there is nothing of it the caller can be told which of its handles was refused by.
pub const RECEIPT_HANDLE_NOT_VALID_MESSAGE: &str = "The receipt handle is not valid.";

/// How a batch entry of the queue's OWN receive path states the same fault: the two paths are
/// reached by different operations and word the class differently, so which sentence an entry
/// carries follows the path the operation addresses ([`QueueRecordPath`]) rather than the
/// operation's name.
///
/// FIXED text as well, and for the same reason.
pub const RECEIPT_HANDLE_IS_INVALID_MESSAGE: &str = "The input receipt handle is invalid.";

/// Whether the value a batch entry carried where a receipt handle was expected is WRITTEN as a
/// receipt handle of this service: the opaque token [`receipt_handle`] hands out, which is what
/// [`decoded_receipt_handle_token`] reads a payload back out of.
///
/// It decides ONE thing: whether the sentence an entry carries quotes the value back. A value
/// written as a handle is one the caller was plausibly handed, so naming it tells a caller
/// presenting a batch of handles WHICH of them was refused; a value that is no such token was
/// never one, so the entry states the class alone.
pub fn is_receipt_handle_token(receipt_handle: &str) -> bool {
    decoded_receipt_handle_token(receipt_handle).is_some()
}

/// The payload the token `value` carries, or `None` for a value written as no handle of this
/// service.
///
/// A handle is handed out as ONE complete encoded token: the codec is the workspace's own base64
/// (`aws_smithy_types::base64`), the payload is the TEXT identifying the delivery
/// ([`receipt_handle`]), and the encoding is terminated by the padding base64 closes a token with.
/// So a word that merely happens to be writable in the alphabet, an unterminated group of it, and
/// an encoding whose payload is no text are alike no handle: RECORDED — two values alike in that
/// alphabet and differing in the terminator earn different sentences, the terminated one naming
/// the value back and the other stating the class alone.
///
/// The decode is bounded by the length the member itself admits ([`MAX_RECEIPT_HANDLE_LENGTH`])
/// before anything is allocated from a request-controlled value.
fn decoded_receipt_handle_token(value: &str) -> Option<String> {
    if !value.ends_with(TOKEN_TERMINATOR) || value.len() > MAX_RECEIPT_HANDLE_LENGTH {
        return None;
    }
    String::from_utf8(::aws_smithy_types::base64::decode(value).ok()?).ok()
}

/// What terminates one encoded token: base64's own padding character, which closes the last group
/// of an encoding whose payload does not fill it.
const TOKEN_TERMINATOR: char = '=';

/// The longest a receipt handle a request carries may be, as its own member declares
/// (`smithy_query(query="shape",shape="ReceiptHandle")` -> `@length` 1..1024).
pub const MAX_RECEIPT_HANDLE_LENGTH: usize = 1024;

/// How the same fault is worded for a value that IS written as that token and names no record of
/// this queue: the rejected handle is quoted, so a consumer presenting several handles in one
/// batch is told which one was refused.
///
/// The quoted text is the entry's own value, and it is echoed only once the value is known to be
/// written as a handle ([`is_receipt_handle_token`]), so nothing a caller supplied in another form
/// reaches the sentence.
pub fn unissued_receipt_handle_message(receipt_handle: &str) -> String {
    format!("The input receipt handle {receipt_handle:?} is not a valid receipt handle.")
}

/// The sentence the `Failed` entry of a batch operation carries for a receipt handle the queue
/// holds no record under on the path `path`: the quoted form for a value written as a handle of
/// this service, and the path's own fixed sentence for every other value.
///
/// ONE rule for the five batch operations of the record surface, so two of them never word one
/// entry failure differently.
pub fn receipt_handle_entry_message(path: QueueRecordPath, receipt_handle: &str) -> String {
    if is_receipt_handle_token(receipt_handle) {
        return unissued_receipt_handle_message(receipt_handle);
    }
    match path {
        QueueRecordPath::Queue => RECEIPT_HANDLE_IS_INVALID_MESSAGE.to_string(),
        QueueRecordPath::DeadLetter => RECEIPT_HANDLE_NOT_VALID_MESSAGE.to_string(),
    }
}

/// The `ErrorCode` a batch entry carries when its receipt handle is not one the queue holds a
/// record under: one of "ResourceNotFoundException, InvalidArgumentException,
/// ThrottlingException, or InternalFailureException"
/// (`AcknowledgeQueueRecordsErrorEntry$ErrorCode`), and the one of them that is about the VALUE
/// the entry carried — the queue the request named was found, so what the entry reports is its
/// own argument and not a missing resource.
pub const ENTRY_ERROR_CODE_INVALID_ARGUMENT: &str = "InvalidArgumentException";

/// The stored instant the timestamp `at` a REQUEST carried names, or `None` when that
/// timestamp names no instant this emulator can hold.
///
/// Two rejections, both of a value a caller controls: one too far from the epoch to be a
/// millisecond count at all ([`requested_millis`]), and one so far from it that the instant it
/// names cannot be represented on this host — the add is CHECKED, because a request-controlled
/// addend reaching the panicking operator would unwind the handler.
///
/// ONE rule for every queue member that carries an epoch date, so the create and any later
/// reader read one the same way.
pub fn requested_instant(at: ::aws_smithy_types::DateTime) -> Option<SystemTime> {
    let millis = u64::try_from(requested_millis(at)?).ok()?;
    UNIX_EPOCH.checked_add(Duration::from_millis(millis))
}

/// The ARN a queue created in `region` at `created_at` under `name` is addressed by, inside the
/// `QueueARN` pattern (`^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$`).
///
/// "The resource identifier in the ARN is generated when the queue is created and is not
/// derived from QueueName" (`QueueDescription$QueueARN`), so the resource segment is an
/// identifier DERIVED from what identifies the queue — its region, its name and the instant it
/// was created at — through a digest crate, the same way a channel's id is
/// ([`channel_id`]): two queues differ, a name re-created after a delete differs from the
/// queue it replaces, and the value a read reports never changes. Nothing here authenticates
/// or protects anything; the digest is only how the three parts are folded into one short id.
pub fn queue_arn(region: &str, name: &str, created_at: SystemTime) -> String {
    let seed = format!("queue/{region}/{name}/{}", epoch_millis(created_at));
    let digest = <::sha2::Sha256 as ::sha2::Digest>::digest(seed.as_bytes());
    ::engine::emulator_arn(
        SERVICE_ARN_NAMESPACE,
        region,
        &format!("queue/{}", ::hex::encode(&digest[..RECORD_ID_DIGEST_BYTES])),
    )
}

/// The `RecordId` of the stream record `sequence_number` names on `shard_id` of the stream
/// `stream_arn` names: "This value stays the same across every delivery of the record, and it
/// is the same in every queue on the stream that delivers the record"
/// (`QueueRecord$RecordId`), so it is derived from the record's place in the STREAM and from
/// nothing of the queue. Hex-encoded, which is inside the member's `^[a-z0-9]+$` pattern and
/// its `@length` of 1..64.
pub fn record_id(stream_arn: &str, shard_id: &str, sequence_number: &str) -> String {
    let seed = format!("{stream_arn}/{shard_id}/{sequence_number}");
    let digest = <::sha2::Sha256 as ::sha2::Digest>::digest(seed.as_bytes());
    ::hex::encode(&digest[..RECORD_ID_DIGEST_BYTES])
}

/// The receipt handle the `deliveries`-th delivery of the record `record_id` names out of the
/// queue `queue_arn` names is issued under: "The identifier you use to acknowledge this
/// record, change its visibility, or restore it after it becomes a dead-letter record. A new
/// receipt handle is issued each time the record is received"
/// (`QueueRecord$ReceiptHandle`), inside its modelled `@length` of 1..1024.
///
/// Opaque to a client, and derived from the queue, the record and which delivery it is, so no
/// two deliveries of one record share a handle and a handle of one queue names nothing in
/// another.
///
/// Handed out as ONE encoded token — the base64 encoding of the identifier the digest folds those
/// three into — which is the form a value is READ as a handle of this service in
/// ([`decoded_receipt_handle_token`]): a refusal names a handle back only where the value was
/// written the way this service writes one.
pub fn receipt_handle(queue_arn: &str, record_id: &str, deliveries: u64) -> String {
    let seed = format!("{queue_arn}/{record_id}/{deliveries}");
    let digest = <::sha2::Sha256 as ::sha2::Digest>::digest(seed.as_bytes());
    ::aws_smithy_types::base64::encode(::hex::encode(digest))
}
