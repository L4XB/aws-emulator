// SPDX-License-Identifier: CC0-1.0

//! Server access logging for a vector bucket: the configuration a put stores and a get
//! reports, and the requirements the TARGET bucket of the delivery has to meet.
//!
//! A vector bucket carries AT MOST ONE logging configuration, held as
//! [`VectorBucketRecord::logging`](super::VectorBucketRecord::logging): `Some` while
//! logging is enabled on it, `None` while it is not. "To disable logging, specify an
//! empty `vectorBucketLoggingStatus`" (`PutVectorBucketLogging$vectorBucketLoggingStatus`),
//! so a status carrying no `loggingEnabled` is the request to go back to `None`, and "if
//! logging is disabled, `loggingEnabled` is absent" from what a get reports
//! (`GetVectorBucketLoggingOutput$vectorBucketLoggingStatus`) — which is why the stored
//! form is an `Option` of the enabled configuration rather than a flag beside it.
//!
//! The TARGET of the delivery is a general purpose bucket of Amazon S3, not of this
//! service, so the requirements on it are resolved where that service holds it: IN THIS
//! PROCESS. The hop goes through the operation callback every emulated service reaches
//! another through ([`::service_common::s3_client`], over
//! [`smithy_server_runtime::EmbeddedEmulator::http_client`]), which dispatches the call
//! back into this same emulator: no socket is opened, no name is resolved, and nothing
//! outside this process is reachable from it. The address that transport is handed is a
//! CONSTANT of this crate ([`HOP_REGION`]) — no part of a request reaches it — and the
//! caller's target bucket name travels as a request MEMBER of that call, checked against
//! the shared bucket-name grammar before it is sent.
//!
//! Nothing is withheld on evidence that is not there — an emulator assembled with no
//! Amazon S3 to ask, and an answer that could not be read, leave the put to be served —
//! which is the rule every cross-service pre-condition in this tree follows (see also
//! [`super::key_access`], which resolves a KMS key the same way).

use super::LookupError;
use crate::ops::types::{
    LoggingEnabled, PartitionedPrefix, TargetObjectKeyFormat, VectorBucketLoggingStatus,
};

/// The logging configuration a vector bucket carries while logging is ENABLED on it: the
/// members of `LoggingEnabled`, each of which the model makes `@required`, so a stored
/// record carries all three or does not exist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoggingRecord {
    /// `LoggingEnabled$targetBucket` — "the name of the general purpose bucket that logs
    /// are delivered to".
    pub target_bucket: String,
    /// `LoggingEnabled$targetPrefix` — "the prefix for the keys of the log objects that
    /// are delivered to the target bucket", which may be the empty string.
    pub target_prefix: String,
    /// `PartitionedPrefix$partitionDateSource` — "the date to use for the log object key
    /// partitions". The model's `TargetObjectKeyFormat` holds the single member
    /// `partitionedPrefix` ("only `partitionedPrefix` is supported"), which holds this one,
    /// so the key format is this value and nothing else is stored for it.
    pub partition_date_source: String,
}

/// The greatest `targetPrefix` this service accepts: "the prefix can be up to 800 bytes in
/// UTF-8 encoding" (`LoggingEnabled$targetPrefix`'s own documentation). The model declares
/// no `@length` for the member, so the bound is enforced here rather than by the request
/// walk.
pub const MAX_TARGET_PREFIX_BYTES: usize = 800;

/// The `fieldList` path a refusal about the delivery's target names, as the model spells
/// that member of `LoggingEnabled`.
pub const TARGET_BUCKET_PATH: &str = "targetBucket";

/// The `fieldList` path a refusal about the delivery's key prefix names, as the model
/// spells that member of `LoggingEnabled`.
pub const TARGET_PREFIX_PATH: &str = "targetPrefix";

/// The `ValidationException` sentence for a `targetPrefix` past [`MAX_TARGET_PREFIX_BYTES`]:
/// it states the LIMIT, which is a property of the API, and nothing from the request.
pub fn target_prefix_too_long() -> String {
    format!("targetPrefix must be at most {MAX_TARGET_PREFIX_BYTES} bytes in UTF-8 encoding")
}

/// Why the target bucket a `loggingEnabled` names cannot receive this vector bucket's logs.
///
/// "When you enable or update logging, PutVectorBucketLogging checks that the target bucket
/// is in the same Amazon Web Services Region and owned by the same Amazon Web Services
/// account as the vector bucket, doesn't use SSE-KMS or DSSE-KMS default encryption, and
/// doesn't have S3 Object Lock enabled. If a check fails, the request returns a
/// ValidationException that identifies the failed requirement" (this operation's own
/// documentation) — so there is one variant per published requirement, and each states that
/// requirement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetBucketRefusal {
    /// Amazon S3 holds no such general purpose bucket for this account. A caller cannot
    /// tell a bucket of another account from one that does not exist — the check is made
    /// with the caller's own `s3:ListBucket` permission — so both are the ownership
    /// requirement failing.
    NotOwned,
    /// The bucket is held in another Region than the one the vector bucket answers in.
    OtherRegion,
    /// The bucket's default encryption is server-side encryption with KMS keys, in either
    /// of the two forms ([`KMS_DEFAULT_ENCRYPTION_ALGORITHMS`]).
    KmsDefaultEncryption,
    /// The bucket has S3 Object Lock enabled.
    ObjectLockEnabled,
}

impl TargetBucketRefusal {
    /// The sentence this refusal goes out with: the requirement that failed, named the way
    /// the published requirement list names it, carrying no value from the request.
    pub const fn message(self) -> &'static str {
        match self {
            Self::NotOwned => {
                "The target bucket must be owned by the same Amazon Web Services account as \
                 the vector bucket"
            }
            Self::OtherRegion => {
                "The target bucket must be in the same Amazon Web Services Region as the \
                 vector bucket"
            }
            Self::KmsDefaultEncryption => {
                "The target bucket must not use SSE-KMS or DSSE-KMS default encryption"
            }
            Self::ObjectLockEnabled => "The target bucket must not have S3 Object Lock enabled",
        }
    }

    /// This refusal as the modelled 400, naming [`TARGET_BUCKET_PATH`] in `fieldList`.
    pub fn lookup_error(self) -> LookupError {
        LookupError::invalid(TARGET_BUCKET_PATH, self.message())
    }
}

/// The `ServerSideEncryption` values that ARE encryption with KMS keys: SSE-KMS and
/// DSSE-KMS, as Amazon S3's own `ServerSideEncryption` enum spells them.
const KMS_DEFAULT_ENCRYPTION_ALGORITHMS: [&str; 2] = ["aws:kms", "aws:kms:dsse"];

/// The value Amazon S3's `ObjectLockConfiguration$ObjectLockEnabled` takes when Object Lock
/// is enabled on a bucket; its enum publishes no other.
const OBJECT_LOCK_ENABLED: &str = "Enabled";

/// The error code Amazon S3 refuses a read of a bucket's Object Lock configuration with when
/// the bucket carries none: `ObjectLockConfigurationNotFoundError`, which its own error list
/// names for that condition. `GetObjectLockConfiguration` reports the configuration as its
/// whole payload, so a success has no way to say "there is none" — which is why the absence
/// of the configuration arrives as this refusal.
const OBJECT_LOCK_NOT_CONFIGURED_CODE: &str = "ObjectLockConfigurationNotFoundError";

/// The Region label the in-process hop to Amazon S3 is ADDRESSED under: a constant of this
/// crate, so no part of a request reaches the address that hop names.
///
/// Addressing only. This emulator serves every Region through one in-process endpoint and
/// holds one account's buckets, so the label in the URL decides nothing about which bucket
/// is resolved or what is reported about it. The Region the REQUEST was signed for is DATA
/// here: it is the Region the target bucket's own has to equal, compared after Amazon S3
/// has answered.
const HOP_REGION: &str = super::DEFAULT_REGION;

/// The logging configuration `status` asks this bucket to carry: `None` when it names no
/// `loggingEnabled`, which is how the API asks for logging to be DISABLED.
pub fn requested(status: &VectorBucketLoggingStatus) -> Option<LoggingRecord> {
    let enabled = status.logging_enabled.as_ref()?;
    Some(LoggingRecord {
        target_bucket: enabled.target_bucket.clone(),
        target_prefix: enabled.target_prefix.clone(),
        partition_date_source: enabled
            .target_object_key_format
            .partitioned_prefix
            .partition_date_source
            .clone(),
    })
}

/// The `vectorBucketLoggingStatus` a read of a bucket carrying `record` reports: the stored
/// configuration, or the EMPTY status for a bucket logging is disabled on.
pub fn status_view(record: Option<&LoggingRecord>) -> VectorBucketLoggingStatus {
    VectorBucketLoggingStatus {
        logging_enabled: record.map(|record| LoggingEnabled {
            target_bucket: record.target_bucket.clone(),
            target_prefix: record.target_prefix.clone(),
            target_object_key_format: TargetObjectKeyFormat {
                partitioned_prefix: PartitionedPrefix {
                    partition_date_source: record.partition_date_source.clone(),
                },
            },
        }),
    }
}

/// Why `record` is not a configuration this service accepts, from the request ALONE — the
/// bound the API publishes on the key prefix — or `Ok(())` when nothing in it is out of
/// bounds.
pub fn validate(record: &LoggingRecord) -> Result<(), LookupError> {
    if record.target_prefix.len() > MAX_TARGET_PREFIX_BYTES {
        return Err(LookupError::invalid(
            TARGET_PREFIX_PATH,
            target_prefix_too_long(),
        ));
    }
    Ok(())
}

/// Why the target bucket `record` names cannot receive the logs of a vector bucket in
/// `region`, as Amazon S3 reports that bucket, or `None` when every published requirement
/// holds — and when there is no answer to read at all (see the module docs).
///
/// Call it with NO store guard held: it awaits.
pub async fn target_bucket_refusal(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    record: &LoggingRecord,
) -> Option<TargetBucketRefusal> {
    let target = record.target_bucket.as_str();
    // A name no general purpose bucket can have is a name Amazon S3 holds no bucket under,
    // which is the ownership requirement failing — and it is checked BEFORE the name is put
    // in a request, so the only caller text this hop carries is a name of that grammar
    // (lower-case alphanumerics, dots and hyphens). The rule is the shared one, so this
    // service does not restate what a bucket name may be.
    if !::service_common::s3_bucket_name::is_well_formed(target) {
        return Some(TargetBucketRefusal::NotOwned);
    }
    // The client dispatches IN PROCESS, through this request's own operation callback, and
    // is addressed under [`HOP_REGION`] — a constant — so neither the destination of the
    // call nor its authority is chosen by anything in the request.
    let client = ::service_common::s3_client::s3_client(ctx.callback(), HOP_REGION);

    // Whether the bucket is there at all, and where it is held: `HeadBucket` is the
    // operation Amazon S3 documents for the first ("you can use this operation to determine
    // if a bucket exists") and reports the second (`HeadBucketOutput$BucketRegion`). What
    // its refusal ESTABLISHED is classified by the shared reading of an object store's
    // answer, so "the store says there is no such bucket" is told apart from "nothing
    // answered" exactly as it is everywhere else.
    match client.head_bucket().bucket(target).send().await {
        Ok(answer) => match answer.bucket_region() {
            Some(held) if !held.eq_ignore_ascii_case(region) => {
                return Some(TargetBucketRefusal::OtherRegion)
            }
            Some(_) => {}
            // An answer that names no Region leaves the same-Region requirement
            // UNRESOLVED rather than satisfied: it is evidence that is not there, so it is
            // traced and the put is served, the way the branches below treat an answer they
            // cannot read.
            None => {
                unresolved(target, "the target bucket's Region");
                return None;
            }
        },
        Err(error) => {
            return match ::service_common::s3_object_read::answered_refusal(&error) {
                ::service_common::s3_object_read::ObjectRead::Absent => {
                    Some(TargetBucketRefusal::NotOwned)
                }
                _ => {
                    unresolved(target, "whether Amazon S3 holds the target bucket");
                    None
                }
            };
        }
    }

    // The bucket's DEFAULT encryption, which is what the requirement is about: a bucket
    // nothing has configured reports the S3 managed default, so this refuses only a
    // configuration that really names a KMS algorithm.
    match client.get_bucket_encryption().bucket(target).send().await {
        Ok(answer) => {
            let kms_default = answer
                .server_side_encryption_configuration()
                .map(|configuration| configuration.rules())
                .unwrap_or_default()
                .iter()
                .filter_map(|rule| rule.apply_server_side_encryption_by_default())
                .any(|applied| {
                    KMS_DEFAULT_ENCRYPTION_ALGORITHMS.contains(&applied.sse_algorithm().as_str())
                });
            if kms_default {
                return Some(TargetBucketRefusal::KmsDefaultEncryption);
            }
        }
        Err(_) => {
            unresolved(target, "the target bucket's default encryption");
            return None;
        }
    }

    // And whether Object Lock is enabled on it. Amazon S3 refuses this read for a bucket
    // that has no Object Lock configuration at all, which is the same answer to this
    // question: Object Lock is not enabled, so the requirement holds.
    match client
        .get_object_lock_configuration()
        .bucket(target)
        .send()
        .await
    {
        Ok(answer) => {
            if answer
                .object_lock_configuration()
                .and_then(|configuration| configuration.object_lock_enabled())
                .is_some_and(|enabled| enabled.as_str() == OBJECT_LOCK_ENABLED)
            {
                return Some(TargetBucketRefusal::ObjectLockEnabled);
            }
        }
        Err(error) => {
            // "Object Lock configuration does not exist for this bucket" is what Amazon S3
            // refuses this read with for a bucket that carries no Object Lock configuration
            // at all ([`OBJECT_LOCK_NOT_CONFIGURED_CODE`]), which IS the answer that the
            // requirement holds. Any other refusal is evidence that is not there, so it is
            // traced rather than read as compliance.
            if ::aws_smithy_types::error::metadata::ProvideErrorMetadata::code(&error)
                != Some(OBJECT_LOCK_NOT_CONFIGURED_CODE)
            {
                unresolved(target, "whether the target bucket has S3 Object Lock enabled");
            }
            return None;
        }
    }
    None
}

/// Trace a requirement this emulator could not resolve against Amazon S3, which is a
/// deployment with no such service to ask rather than a requirement that failed.
///
/// The caller's own bucket name is rendered in its escaped `Debug` form, so a value carrying
/// a newline cannot forge a log line.
fn unresolved(bucket: &str, question: &str) {
    ::tracing::warn!(
        bucket = ?bucket,
        question = ?question,
        "a vector bucket's logging target could not be resolved against Amazon S3"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One `loggingEnabled` with these members, for a table row.
    fn enabled(bucket: &str, prefix: &str, source: &str) -> VectorBucketLoggingStatus {
        VectorBucketLoggingStatus {
            logging_enabled: Some(LoggingEnabled {
                target_bucket: bucket.to_string(),
                target_prefix: prefix.to_string(),
                target_object_key_format: TargetObjectKeyFormat {
                    partitioned_prefix: PartitionedPrefix {
                        partition_date_source: source.to_string(),
                    },
                },
            }),
        }
    }

    /// RULE: the status a get reports is the status a put stored, member for member, and an
    /// EMPTY status both means and reports "logging is disabled".
    ///
    /// The rows differ along what the rule generalises over: whether logging is enabled at
    /// all, the prefix form (absent, nested, at the published bound), and the
    /// `partitionDateSource` — both values the model's enum publishes
    /// (`smithy_query(query="shape", shape="PartitionDateSource")`).
    #[test]
    fn a_logging_status_round_trips_through_the_stored_record() {
        let rows: [(&str, VectorBucketLoggingStatus); 6] = [
            (
                "logging disabled: an empty status",
                VectorBucketLoggingStatus {
                    logging_enabled: None,
                },
            ),
            (
                "an empty prefix, partitioned by event time",
                enabled("logs-bucket", "", "EventTime"),
            ),
            (
                "a nested prefix, partitioned by delivery time",
                enabled("logs-bucket", "vectors/logs/", "DeliveryTime"),
            ),
            (
                "a prefix with no trailing delimiter",
                enabled("other-logs", "prefix", "EventTime"),
            ),
            (
                "a prefix at the published byte bound",
                enabled(
                    "logs-bucket",
                    &"p".repeat(MAX_TARGET_PREFIX_BYTES),
                    "EventTime",
                ),
            ),
            (
                "a multi-byte prefix at the published byte bound",
                enabled(
                    "logs-bucket",
                    &"\u{00e9}".repeat(MAX_TARGET_PREFIX_BYTES / 2),
                    "DeliveryTime",
                ),
            ),
        ];

        for (case, status) in rows {
            let record = requested(&status);
            if let Some(record) = record.as_ref() {
                assert!(
                    validate(record).is_ok(),
                    "case {case:?}: must be accepted, got {:?}",
                    validate(record)
                );
            }
            let reported = status_view(record.as_ref());
            assert_eq!(
                reported.logging_enabled.is_some(),
                status.logging_enabled.is_some(),
                "case {case:?}: whether logging is enabled must survive, got {reported:?}"
            );
            match (&reported.logging_enabled, &status.logging_enabled) {
                (Some(reported), Some(stored)) => {
                    let reported = (
                        reported.target_bucket.as_str(),
                        reported.target_prefix.as_str(),
                        reported
                            .target_object_key_format
                            .partitioned_prefix
                            .partition_date_source
                            .as_str(),
                    );
                    let expected = (
                        stored.target_bucket.as_str(),
                        stored.target_prefix.as_str(),
                        stored
                            .target_object_key_format
                            .partitioned_prefix
                            .partition_date_source
                            .as_str(),
                    );
                    assert_eq!(
                        reported, expected,
                        "case {case:?}: expected {expected:?}, got {reported:?}"
                    );
                }
                (None, None) => {}
                (reported, stored) => panic!(
                    "case {case:?}: expected {stored:?} to round-trip, got {reported:?}"
                ),
            }
        }
    }

    /// RULE: a `targetPrefix` is accepted up to [`MAX_TARGET_PREFIX_BYTES`] BYTES of UTF-8
    /// and refused past it, so the length counted is the encoded length rather than the
    /// number of characters.
    ///
    /// The rows walk the published bound from both sides, in one-byte and two-byte
    /// characters, because a boundary is where an off-by-one lives.
    #[test]
    fn a_target_prefix_is_bounded_by_its_encoded_byte_length() {
        let rows: [(&str, String, bool); 7] = [
            ("the empty prefix", String::new(), true),
            ("one byte", "p".to_string(), true),
            (
                "one byte under the bound",
                "p".repeat(MAX_TARGET_PREFIX_BYTES - 1),
                true,
            ),
            (
                "the bound itself",
                "p".repeat(MAX_TARGET_PREFIX_BYTES),
                true,
            ),
            (
                "one byte over the bound",
                "p".repeat(MAX_TARGET_PREFIX_BYTES + 1),
                false,
            ),
            (
                "two-byte characters at the bound",
                "\u{00e9}".repeat(MAX_TARGET_PREFIX_BYTES / 2),
                true,
            ),
            (
                "two-byte characters one character past the bound",
                "\u{00e9}".repeat(MAX_TARGET_PREFIX_BYTES / 2 + 1),
                false,
            ),
        ];

        for (case, prefix, accepted) in rows {
            let record = LoggingRecord {
                target_bucket: "logs-bucket".to_string(),
                target_prefix: prefix,
                partition_date_source: "EventTime".to_string(),
            };
            let answer = validate(&record);
            assert_eq!(
                answer.is_ok(),
                accepted,
                "case {case:?}: expected accepted={accepted}, got {answer:?}"
            );
            if let Err(error) = answer {
                let exception = error.validation_exception();
                assert_eq!(
                    exception.message,
                    target_prefix_too_long(),
                    "case {case:?}: must state the published limit, got {exception:?}"
                );
                assert_eq!(
                    exception
                        .field_list
                        .as_ref()
                        .and_then(|fields| fields.first())
                        .map(|field| field.path.clone()),
                    Some(TARGET_PREFIX_PATH.to_string()),
                    "case {case:?}: must name the member that failed, got {exception:?}"
                );
            }
        }
    }

    /// RULE: each published requirement on the target bucket has its own sentence, naming
    /// that requirement and carrying nothing from the request.
    #[test]
    fn each_target_bucket_requirement_states_itself() {
        let rows = [
            (TargetBucketRefusal::NotOwned, "account"),
            (TargetBucketRefusal::OtherRegion, "Region"),
            (TargetBucketRefusal::KmsDefaultEncryption, "SSE-KMS"),
            (TargetBucketRefusal::ObjectLockEnabled, "Object Lock"),
        ];
        let mut seen: Vec<&str> = Vec::new();
        for (refusal, requirement) in rows {
            let message = refusal.message();
            assert!(
                message.contains(requirement),
                "case {refusal:?}: must name the {requirement:?} requirement, got {message:?}"
            );
            assert!(
                !seen.contains(&message),
                "case {refusal:?}: every requirement must state itself, got {message:?} twice"
            );
            seen.push(message);
            let field = refusal.lookup_error().validation_exception();
            assert_eq!(
                field
                    .field_list
                    .as_ref()
                    .and_then(|fields| fields.first())
                    .map(|entry| entry.path.clone()),
                Some(TARGET_BUCKET_PATH.to_string()),
                "case {refusal:?}: must name the target member, got {field:?}"
            );
        }
    }
}
