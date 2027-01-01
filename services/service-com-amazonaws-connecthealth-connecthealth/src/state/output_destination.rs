// SPDX-License-Identifier: CC0-1.0

//! The output DESTINATION a start of this service is configured with, resolved against the
//! object store that OWNS it before the start is accepted.
//!
//! A medical coding job does not keep its work product here: the codes document goes to the
//! Amazon S3 location the start configured ("Amazon Connect Health writes the results to the
//! output Amazon S3 location",
//! `smithy_query(query="doc",shape="StartMedicalCodingJob",model_path="services/service-com-amazonaws-connecthealth-connecthealth/smithy-model/com-amazonaws-connecthealth-connecthealth.json")`),
//! which is a place in the CALLER's own account. So a start carries a promise about storage
//! this service does not own, and the promise is checked while the call is being served rather
//! than assumed — otherwise a caller is told the job started and later finds no results
//! anywhere.
//!
//! THE RULE, one level above either question: a start whose configured output location the
//! object store cannot serve for its caller is refused while the call is being served and
//! mints nothing. WHICH refusal follows what that store answered, because the two are
//! different facts about the destination which a caller fixes differently — one by creating
//! the bucket, the other by granting itself the write:
//!
//! * a location whose BUCKET the store answers it does not hold is a destination that does not
//!   resolve at all ([`UnusableOutputDestination::NotFound`]). The question is asked of the
//!   store as this service's own call to it
//!   ([`::service_common::s3_client::bucket_is_absent`]), so the answer does not depend on
//!   what any principal may do with the bucket;
//! * a location the CALLER may not write into is a destination this service cannot deliver
//!   into on that caller's behalf ([`UnusableOutputDestination::WriteWithheld`]). The results
//!   are stored in the caller's account with the caller's permissions, so the question is put
//!   to the object store as a WRITE made FOR that caller ([`write_check`]) rather than decided
//!   here: that store weighs the documents in force on the principal and the bucket's own
//!   policy exactly as it weighs them for the caller's own `PutObject`.
//!
//! The write the second question is asked with is the shared access check every service
//! pointed at a destination makes ([`::service_common::s3_access_check`]): an empty object of a
//! fixed name directly under the location's path, because the results are not there yet and a
//! bucket that merely exists is not one the service may deliver into. What this service adds
//! is that the object is taken back OUT once the store has taken it
//! ([`remove_check_object`]) — a start leaves the destination holding exactly what it held
//! before, and what the check establishes is the access rather than anything stored.
//!
//! Only what the object store ANSWERED refuses a start. An emulator assembled with no object
//! storage to ask, a call nothing answered, and an answer about something other than this
//! location all establish NOTHING, so the start is served: a refusal is grounded in what the
//! owning service said and never assumed from silence, which is the rule every cross-service
//! pre-condition of this tree follows.
//!
//! Nothing here reaches the network: every question travels the in-process hop every emulated
//! service reaches another through, so no socket is opened and no address a request body names
//! is contacted.
//!
//! Re-exported from [`crate::state`], so a handler names `crate::state::…` for these exactly
//! as it does for the records they are about.

use ::service_common::s3_access_check::CheckedLocation;
use ::smithy_server_runtime::OperationContext;

// The end-to-end reading of this rule — which answer of the object store refuses a start, and
// in which modelled shape — is driven through both services in
// `tests/all/client_refusal_is_modelled/medical_coding_output_destination.rs`, where the
// object store can be mounted beside this service.

/// Why a start naming an output location whose bucket the object store does not hold is
/// refused.
///
/// WHOLLY FIXED text: it interpolates nothing at all — not the bucket, not the URI, not the
/// member the location arrived in — so a caller probing names through this endpoint learns
/// nothing about which buckets the account holds.
pub const S3_RESOURCE_NOT_FOUND_MESSAGE: &str = "S3 resource not found.";

/// Why a start whose caller may not write into the configured output location is refused.
///
/// FIXED text as well, and for the same reason: the refusal says the write is not the caller's
/// to make and nothing about the principal, the bucket, or the documents that withheld it.
pub const S3_WRITE_ACCESS_DENIED_MESSAGE: &str = "Access denied to write S3 resource.";

/// The name of the object the write check stores under the location's path.
///
/// A name of this SERVICE rather than anything read off the request, so two starts pointed at
/// one location check it at one key; it is taken back out as soon as the store has taken it
/// ([`unusable_output_destination`]).
const WRITE_ACCESS_CHECK_OBJECT: &str = "_health-agent-write-access-check";

/// This service's endpoint prefix, which its regional endpoint name is built from.
const ENDPOINT_PREFIX: &str = "health-agent";

/// The provider name the credential ONE write made on the caller's behalf carries: it names
/// this service's path to the object rather than any AWS credential source, and never travels
/// on the wire.
const SESSION_CREDENTIAL_PROVIDER: &str = "aws-emulator-forward-access-session";

/// This service's regional endpoint name, which is what the directory of in-flight calls
/// records as the service a write is arriving THROUGH.
fn via_service(region: &str) -> String {
    format!("{ENDPOINT_PREFIX}.{region}.amazonaws.com")
}

/// What the object store answered about a configured output location that makes it unusable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnusableOutputDestination {
    /// The store answered that it holds no bucket under the name the location named.
    NotFound,
    /// The store answered that it does not permit the caller the write this service would make
    /// into that location.
    WriteWithheld,
}

impl UnusableOutputDestination {
    /// The sentence a start refused for this answer carries.
    #[must_use]
    pub fn message(self) -> &'static str {
        match self {
            Self::NotFound => S3_RESOURCE_NOT_FOUND_MESSAGE,
            Self::WriteWithheld => S3_WRITE_ACCESS_DENIED_MESSAGE,
        }
    }
}

/// What makes the output location `s3_output_path` unusable as this start's destination, or
/// `None` when the object store resolved it and took the write made for this caller — and also
/// when nothing about it was established at all (see the module docs).
///
/// `None` for a value that names no bucket, too: the SHAPE of a location is what the request
/// boundary refuses, and such a value leaves nothing for any store to be asked about.
///
/// Call it with NO store guard held — it awaits.
pub async fn unusable_output_destination<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &OperationContext<'_>,
    region: &str,
    s3_output_path: &str,
) -> Option<UnusableOutputDestination> {
    let (bucket, prefix) = ::service_common::s3_uri::bucket_and_prefix(s3_output_path)?;
    // The destination has to RESOLVE before anything about permission is asked: whether the
    // bucket is there is a fact about the location, which this service's own question to the
    // store answers whatever any principal may do with it.
    if ::service_common::s3_client::bucket_is_absent(ctx, region, &bucket).await {
        return Some(UnusableOutputDestination::NotFound);
    }
    let key =
        ::service_common::s3_access_check::check_object_key(&prefix, WRITE_ACCESS_CHECK_OBJECT);
    match write_check(engine, ctx, region, &bucket, &key).await {
        CheckedLocation::Writable => {
            // The access is established; the object that established it is no part of the
            // destination, so the location is left holding what it held before.
            remove_check_object(ctx, region, &bucket, &key).await;
            None
        }
        CheckedLocation::Denied => Some(UnusableOutputDestination::WriteWithheld),
        // The store answered, between the two questions, that it holds no such bucket: that is
        // still a destination that does not resolve.
        CheckedLocation::BucketAbsent => Some(UnusableOutputDestination::NotFound),
        // Nothing was established about this location, which refuses nothing.
        CheckedLocation::Unestablished => None,
    }
}

/// Ask the object store to take the check write of `key` into `bucket` ON THE CALLER'S BEHALF,
/// and report what it answered.
///
/// The call is made in a FORWARD ACCESS SESSION: this service mints a credential for the one
/// write, records under it that the write arrives through this service for the caller whose own
/// request is being served ([`::service_common::forward_access_sessions`]), and signs the write
/// with it — so the object store resolves the principal from the credential the ORIGINATING
/// request presented and decides the write against exactly the documents that caller's own
/// write would be decided against. The credential and the record live only while the write is
/// in flight: dropping the session forgets the record and deletes the credential.
///
/// A session that could not be opened at all leaves the write to be made with this emulator's
/// own credentials and decided as a direct call, which is the answer every write this service
/// makes already gets.
async fn write_check<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &OperationContext<'_>,
    region: &str,
    bucket: &str,
    key: &str,
) -> CheckedLocation {
    let session =
        ::service_common::forward_access_sessions::open(engine, ctx, &via_service(region));
    let client = match session.as_ref() {
        Some(session) => ::service_common::s3_client::s3_client_signed_as(
            ctx.callback(),
            region,
            ::aws_sdk_s3::config::Credentials::new(
                session.access_key_id().to_string(),
                session.secret_access_key().to_string(),
                None,
                None,
                SESSION_CREDENTIAL_PROVIDER,
            ),
        ),
        None => ::service_common::s3_client::s3_client(ctx.callback(), region),
    };
    // No checksum algorithm is asked for: the check stores no content, so the store records
    // its own default for an object stored without one.
    ::service_common::s3_access_check::store_check_object(&client, bucket, key, None).await
}

/// Take the check object back out of the bucket, so the destination holds what it held before
/// the check.
///
/// Made with this service's OWN in-process client rather than on the caller's behalf: the
/// object is this service's, written by this call and removed by it, and a caller that may
/// write into the location need not also be allowed to remove objects from it. Best effort — a
/// removal the store did not take leaves an empty object of this service's own name behind,
/// which is traced and refuses nothing.
async fn remove_check_object(ctx: &OperationContext<'_>, region: &str, bucket: &str, key: &str) {
    let removed = ::service_common::s3_client::s3_client(ctx.callback(), region)
        .delete_object()
        .bucket(bucket)
        .key(key)
        .send()
        .await;
    if let Err(failure) = removed {
        // The caller's own values are rendered in their escaped `Debug` form, so a bucket name
        // carrying a newline cannot forge a log line.
        ::tracing::warn!(
            bucket = ?bucket,
            key = ?key,
            error = %::aws_smithy_types::error::display::DisplayErrorContext(&failure),
            "this emulator's Amazon S3 did not take back the object that established an output \
             location can be written into"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: each refusal carries the FIXED sentence for what the store answered, character for
    /// character, and interpolates nothing of the request.
    ///
    /// The sentences are spelled out here rather than built from the constants under test, so a
    /// changed wording fails this test.
    #[test]
    fn each_answer_is_refused_in_its_own_fixed_sentence() {
        for (case, answer, expected) in [
            (
                "a bucket the store holds none of",
                UnusableOutputDestination::NotFound,
                "S3 resource not found.",
            ),
            (
                "a write the store does not permit the caller",
                UnusableOutputDestination::WriteWithheld,
                "Access denied to write S3 resource.",
            ),
        ] {
            let stated = answer.message();
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
            assert!(
                !stated.contains("s3://"),
                "case {case:?}: the sentence must name no location, got {stated:?}"
            );
        }
    }

    /// RULE: the write check stands directly under the path the configured location names,
    /// whatever that path is spelled with — so one location is checked at one key, and the
    /// check is made in the bucket that location names.
    ///
    /// The rows span the forms `s3OutputPath` takes inside its shape's pattern
    /// (`^s3://[a-z0-9][\.\-a-z0-9]{1,61}[a-z0-9](/.*)?$`, `smithy_query(query="shape",
    /// shape="MedicalCodingOutputDataConfig")`): a bucket root with and without the separator,
    /// a one-segment prefix either way, a deep prefix, and a location naming an object.
    #[test]
    fn the_write_check_stands_under_the_configured_path() {
        // (case, the configured location, the bucket it names, the key the check stands at)
        for (case, s3_output_path, expected_bucket, expected_prefix) in [
            ("a bucket root", "s3://clinic-codes", "clinic-codes", ""),
            (
                "a bucket root with the separator",
                "s3://clinic-codes/",
                "clinic-codes",
                "",
            ),
            (
                "a one-segment prefix",
                "s3://clinic-codes/codes",
                "clinic-codes",
                "codes/",
            ),
            (
                "a one-segment prefix with the separator",
                "s3://clinic-codes/codes/",
                "clinic-codes",
                "codes/",
            ),
            (
                "a deep prefix",
                "s3://clinic-codes/2026/01/codes/",
                "clinic-codes",
                "2026/01/codes/",
            ),
            (
                "a location naming an object",
                "s3://clinic-codes/codes/run.json",
                "clinic-codes",
                "codes/run.json/",
            ),
        ] {
            let (bucket, prefix) = ::service_common::s3_uri::bucket_and_prefix(s3_output_path)
                .unwrap_or_else(|| panic!("case {case:?}: {s3_output_path:?} names a bucket"));
            assert_eq!(
                bucket, expected_bucket,
                "case {case:?}: expected the bucket {expected_bucket:?}, got {bucket:?}"
            );
            let key = ::service_common::s3_access_check::check_object_key(
                &prefix,
                WRITE_ACCESS_CHECK_OBJECT,
            );
            let expected_key = format!("{expected_prefix}{WRITE_ACCESS_CHECK_OBJECT}");
            assert_eq!(
                key, expected_key,
                "case {case:?}: expected the check key {expected_key:?}, got {key:?}"
            );
        }
    }
}
