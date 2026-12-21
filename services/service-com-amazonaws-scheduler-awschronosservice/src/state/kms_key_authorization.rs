// SPDX-License-Identifier: CC0-1.0

//! Whether the key a write states may be USED for the schedule that write names.
//!
//! `KmsKeyArn` is "the Amazon Resource Name (ARN) for the customer managed KMS key that
//! EventBridge Scheduler will use to encrypt and decrypt your data"
//! (`smithy_query(query="shape",shape="CreateScheduleInput",member="KmsKeyArn")`). Encrypting
//! that data is a CRYPTOGRAPHIC OPERATION on somebody else's resource: the write has the key
//! service draw the data key the schedule's data is encrypted under, and whether that
//! operation may be performed at all is decided by the key's own authorities — its key policy,
//! the grants on it and the identity-based policies of the principal it is performed for.
//! [`super::kms_key`] resolves the REFERENCE (is there such a key, and is it one a data key can
//! be drawn from); this module asks the remaining question, which no fact about the key can
//! answer: may this caller have this service draw one from it for THIS schedule.
//!
//! The question is put the way AWS makes it answerable: the call is made for the schedule, so
//! it carries an ENCRYPTION CONTEXT naming the schedule whose data the key would encrypt
//! ([`SCHEDULE_ARN_CONTEXT_KEY`]), which is what lets one key be confined to one schedule — a
//! key policy conditioned on that context key grants the operation for the schedule it names
//! and for no other. A write naming a schedule the condition excludes is therefore refused as
//! the write is taken, and nothing is persisted: a client that scoped a key to one schedule
//! holds no second schedule under it.
//!
//! ## How the call is made
//!
//! Through the key service itself, over the in-process hop the framework documents for a
//! handler reaching another emulated service
//! ([`smithy_server_runtime::OperationContext::callback`]), with the tree's one builder of
//! that client (`service_common::kms_key`) — so the decision is the very decision a client's
//! own call on the key would get, key policy, grants and identity policies together, rather
//! than a second reading of those documents kept here.
//!
//! The call is made ON THE CALLER'S BEHALF, so it arrives in a forward access session
//! (`service_common::forward_access_sessions`): the key service decides it for the principal
//! whose own request this service is serving, with `kms:ViaService` answering this service's
//! regional endpoint ([`via_service`]) — the two things a key policy written for an
//! EventBridge Scheduler schedule is scoped by. Where no session can be opened the call
//! presents the callback's own credentials and is decided as a direct one, which is the
//! narrower answer and the one every key that is not confined to a service's path already
//! gives.
//!
//! ## What a refusal says
//!
//! What a client is told is this service's OWN sentence for a key it cannot use
//! ([`super::kms_key_refusal`]): EventBridge Scheduler draws no distinction between a key it
//! cannot reach and one the caller's permission on it does not cover — its fixed text names
//! both possibilities and asks the caller to check the key exists and that the principal
//! calling this service has permission to access it — so one sentence states the refusal
//! whichever of the two the key service answered, and the member the caller has to correct
//! (the key the request named) is its one variable part.
//!
//! ## Only an answer ABOUT THE OPERATION refuses a write
//!
//! Nothing that is not the key service refusing the operation refuses a write: an emulator
//! assembled without a key service to ask, a fault, an answer that reached nothing, and an
//! answer about the KEY rather than about the authority over it — the key's state, its kind,
//! its existence — which is [`super::kms_key`]'s question and carries this service's own
//! sentence. A refusal has to be grounded in what the key service said, which is the reason
//! both questions are asked and neither is assumed.
//!
//! Both writes that state a schedule's whole configuration ask it, because both have the
//! service encrypt that schedule's data under the key they name, and both leave the store
//! untouched when the answer is a refusal.

use ::aws_sdk_kms::error::ProvideErrorMetadata;

/// The one encryption-context entry a cryptographic operation for a schedule carries: the ARN
/// of the schedule whose data the key encrypts.
///
/// It is what a key policy confining a key to one schedule is written against — a condition on
/// `kms:EncryptionContext:aws:scheduler:schedule:arn` — so the value has to be the schedule's
/// own ARN as this service reports it ([`super::schedule_arn`]).
pub const SCHEDULE_ARN_CONTEXT_KEY: &str = "aws:scheduler:schedule:arn";

/// The key-service operation a write performs on the key: the schedule's data is encrypted
/// under a data key DRAWN from the customer managed key, which is the operation a key policy
/// grants EventBridge Scheduler for a schedule's encryption.
const DATA_KEY_SPEC: ::aws_sdk_kms::types::DataKeySpec = ::aws_sdk_kms::types::DataKeySpec::Aes256;

/// The value of the `kms:ViaService` condition key for a cryptographic operation this service
/// performs on a caller's behalf: this service's own regional endpoint name
/// (`smithy_query(query="service_info")`: `sigv4Name` `scheduler`), which is what a key policy
/// confining a key to EventBridge Scheduler's use of it names.
#[must_use]
pub fn via_service(region: &str) -> String {
    format!("scheduler.{region}.amazonaws.com")
}

/// Refuse a write whose `KmsKeyArn` names a key the key service will not let this service
/// encrypt THIS schedule's data under, with this service's own sentence for a key it cannot
/// use ([`super::kms_key_refusal`], see the module docs).
///
/// `schedule_arn` is the ARN of the schedule the write addresses, which the operation is
/// performed for and which the encryption context names.
///
/// `None` for a write that states no key, for a value that names no key the key service could
/// hold (nothing to perform an operation on), for a key of another account, which is not this
/// emulator's to hold, and for every answer that is not the key service refusing the operation.
pub async fn kms_key_use_violation<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kms_key_arn: Option<&str>,
    schedule_arn: &str,
) -> Option<String> {
    let key_arn = kms_key_arn.filter(|arn| !arn.is_empty())?;
    if !::service_common::kms_key::could_name_a_key(key_arn) {
        return None;
    }
    let key_region = key_endpoint_region(region, key_arn)?;
    // Held for exactly as long as the call is in flight: dropping it forgets the record and
    // deletes the credential the call was signed with.
    let session =
        ::service_common::forward_access_sessions::open(engine, ctx, &via_service(key_region));
    let client =
        ::service_common::kms_key::kms_client_in_session(ctx, key_region, session.as_ref())?;
    let answered = client
        .generate_data_key()
        .key_id(key_arn)
        .key_spec(DATA_KEY_SPEC)
        .set_encryption_context(Some(encryption_context(schedule_arn)))
        .send()
        .await;
    match answered {
        // The data key is the service's own and is dropped with this call: what the write
        // keeps is the key the schedule names, which every later read reports.
        Ok(_) => None,
        Err(error) => refused_the_operation(&error).then(|| super::kms_key_refusal(key_arn)),
    }
}

/// The encryption context one cryptographic operation for the schedule `schedule_arn` is
/// performed under: the one entry naming that schedule ([`SCHEDULE_ARN_CONTEXT_KEY`]).
#[must_use]
pub fn encryption_context(schedule_arn: &str) -> ::std::collections::HashMap<String, String> {
    ::std::collections::HashMap::from([(
        SCHEDULE_ARN_CONTEXT_KEY.to_string(),
        schedule_arn.to_string(),
    )])
}

/// The Region of the key-service endpoint holding the key `identifier` names: the Region its
/// own ARN names, because that is the endpoint holding it, and the Region the request was
/// signed for for an identifier that carries none (a key id, an alias name).
///
/// `None` where there is no endpoint of this emulator to ask — a key of another account, which
/// is not this emulator's to hold, and a Region that is no Region LABEL, which would name an
/// authority the caller chose — in which case no call is made and nothing is said about the
/// operation. The same reading [`super::kms_key`]'s own lookup makes of an identifier, down to
/// an ARN whose own Region segment is no label falling back to the Region the request was
/// signed for.
fn key_endpoint_region<'value>(
    request_region: &'value str,
    identifier: &'value str,
) -> Option<&'value str> {
    let parsed = ::service_common::arn::parse(identifier);
    if parsed.is_some_and(|arn| {
        !arn.account.is_empty() && arn.account != ::engine::emulator_account_id()
    }) {
        return None;
    }
    parsed
        .and_then(|arn| ::service_common::arn::region_label(arn.region))
        .or_else(|| ::service_common::arn::region_label(request_region))
}

/// Whether the key service REFUSED the operation for want of authority, which is the one
/// answer a write is refused on.
///
/// `false` for everything that is not such an answer: a call that reached no key service at all
/// because this emulator carries none (the in-process transport's own refusal, which names no
/// `kms:` action), a fault, an answer about the key rather than about the authority over it,
/// and an error that reached no answer — none of which establishes anything about the
/// operation.
fn refused_the_operation(
    error: &::aws_sdk_kms::error::SdkError<
        ::aws_sdk_kms::operation::generate_data_key::GenerateDataKeyError,
        ::aws_smithy_runtime_api::client::orchestrator::HttpResponse,
    >,
) -> bool {
    let Some(answered) = error.as_service_error() else {
        ::tracing::debug!(
            error = %::aws_smithy_types::error::display::DisplayErrorContext(error),
            "the key service did not answer the operation a schedule's key would be used for, \
             so the key is not judged against its authorities"
        );
        return false;
    };
    answered.code() == Some(ACCESS_DENIED_CODE)
}

/// The error code the key service answers a cryptographic operation no authority in force
/// reaches for, which is the one class of answer a write is refused on.
const ACCESS_DENIED_CODE: &str = "AccessDeniedException";

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the operation a write performs on the key is performed for the SCHEDULE, so it
    /// carries exactly one encryption-context entry and that entry is the schedule's own ARN
    /// under [`SCHEDULE_ARN_CONTEXT_KEY`] — which is what a key policy conditioned on the
    /// context confines a key to one schedule with.
    ///
    /// The rows differ along the group the schedule lives in and along the schedule's own
    /// name, which is what two schedules sharing one key differ by.
    #[test]
    fn each_operation_names_the_schedule_it_encrypts() {
        let region = "eu-central-1";
        let rows = [
            ("a schedule of the default group", "default", "nightly"),
            ("a schedule of a named group", "payments", "nightly"),
            ("a sibling of the same group", "payments", "nightly-two"),
        ];
        for (case, group, name) in rows {
            let schedule_arn = super::super::schedule_arn(region, group, name);
            let context = encryption_context(&schedule_arn);
            let carried = context.get(SCHEDULE_ARN_CONTEXT_KEY).map(String::as_str);
            assert_eq!(
                carried,
                Some(schedule_arn.as_str()),
                "case {case:?}: expected the context entry {SCHEDULE_ARN_CONTEXT_KEY:?} to \
                 carry {schedule_arn:?}, got {carried:?}"
            );
            assert_eq!(
                context.len(),
                1,
                "case {case:?}: expected exactly one context entry, got {context:?}"
            );
        }
    }

    /// RULE: the operation is performed at the endpoint holding the key — the Region the key's
    /// own ARN names, and the Region the request was signed for for an identifier carrying
    /// none or an ARN whose Region segment is no Region label — and at no endpoint at all for
    /// a key this emulator does not hold.
    ///
    /// The rows differ along the FORM of the identifier (a key ARN, an alias ARN, a bare key
    /// id, an alias name), along the Region it carries, and along whose account it names.
    #[test]
    fn the_operation_is_performed_where_the_key_lives() {
        let account = ::engine::emulator_account_id();
        let key_id = "1234abcd-12ab-34cd-56ef-1234567890ab";
        let rows: Vec<(&str, String, Option<&str>)> = vec![
            ("a bare key id", key_id.to_string(), Some("us-west-2")),
            ("an alias name", "alias/finance".to_string(), Some("us-west-2")),
            (
                "a key ARN of the signing region",
                format!("arn:aws:kms:us-west-2:{account}:key/{key_id}"),
                Some("us-west-2"),
            ),
            (
                "a key ARN of another region",
                format!("arn:aws:kms:ap-south-1:{account}:key/{key_id}"),
                Some("ap-south-1"),
            ),
            (
                "an alias ARN of another region",
                format!("arn:aws:kms:eu-west-1:{account}:alias/finance"),
                Some("eu-west-1"),
            ),
            (
                "a key ARN of another account",
                format!("arn:aws:kms:us-west-2:111122223333:key/{key_id}"),
                None,
            ),
            (
                "a key ARN whose region is no region label",
                format!("arn:aws:kms:../../etc:{account}:key/{key_id}"),
                Some("us-west-2"),
            ),
        ];
        for (case, identifier, expected) in rows {
            let endpoint = key_endpoint_region("us-west-2", &identifier);
            assert_eq!(
                endpoint, expected,
                "case {case:?}: expected the endpoint region {expected:?}, got {endpoint:?}"
            );
        }
        // ...and a request signed for no Region label at all names no endpoint either, for an
        // identifier that carries no Region of its own.
        let unsigned = key_endpoint_region("../../etc", key_id);
        assert_eq!(
            unsigned, None,
            "case \"a request region that is no region label\": expected no endpoint, got \
             {unsigned:?}"
        );
    }

    /// RULE: the value of `kms:ViaService` for an operation this service performs on a
    /// caller's behalf is this service's own regional endpoint name, in the Region the key
    /// lives in. The rows differ along that Region.
    #[test]
    fn the_operation_arrives_through_this_services_endpoint() {
        for (case, region, expected) in [
            ("the signing region", "us-west-2", "scheduler.us-west-2.amazonaws.com"),
            ("another region", "eu-central-1", "scheduler.eu-central-1.amazonaws.com"),
        ] {
            let stated = via_service(region);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}
