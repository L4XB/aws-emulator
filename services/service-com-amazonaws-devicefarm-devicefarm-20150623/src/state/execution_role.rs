// SPDX-License-Identifier: CC0-1.0

//! The session a project's `executionRoleArn` opens, and the job timeout it admits.
//!
//! A project's execution role is "an IAM role to be assumed by the test host for all runs
//! in the project" (`smithy_query(query="doc", shape="CreateProjectRequest",
//! member="executionRoleArn")`), so a run cannot outlast the session that assumption opens:
//! a job timeout above the role's `MaxSessionDuration` describes a run the host could never
//! finish, and Device Farm refuses the project rather than storing it.
//!
//! How long a session that role admits is IAM's to answer, not Device Farm's, so the IAM
//! service mounted in THIS emulator is asked — `GetRole` over the in-process callback
//! ([`service_common::iam_client`], the one construction of that hop), so this crate names
//! no other service's crate — BEFORE any project state is written or changed.
//!
//! NOTHING here reaches the network. The callback is the framework's in-process dispatcher:
//! it hands the request to a service registered in this same process, so no socket is
//! opened and no destination comes from the request.
//!
//! A refusal is GROUNDED in what IAM answered. IAM answering that the account holds no such
//! role is an answer: a role nothing holds grants no more than IAM's own documented default
//! session duration ([`DEFAULT_ROLE_MAX_SESSION_DURATION_SECONDS`]), which is the ceiling a
//! timeout is then measured against. An emulator with no IAM mounted, or an answer that
//! could not be read, is this emulator failing to ASK — nothing is learned, so nothing is
//! refused.

/// The maximum session duration an IAM role admits when nothing raised it: IAM documents
/// `MaxSessionDuration` as the maximum session duration, in seconds, set for a role, for
/// which "the default value of one hour is applied" — so this is a documented duration
/// rather than a chosen one. It is also the ceiling that applies to a role the account holds
/// no record of, which can have raised nothing.
pub const DEFAULT_ROLE_MAX_SESSION_DURATION_SECONDS: i32 = 3600;

/// How the job timeout (stated in minutes) is measured against a session duration (stated
/// in seconds).
const SECONDS_PER_MINUTE: i64 = 60;

/// The IAM resource type an execution role's ARN names.
const ROLE_RESOURCE_TYPE: &str = "role";

/// The message a Device Farm `ArgumentException` carries when a project's job timeout is
/// longer than the session its execution role admits.
///
/// The sentence before the ARN is fixed and the role is echoed verbatim from the request's
/// own member, never re-derived from the store or normalised.
#[must_use]
pub fn job_timeout_beyond_session_message(execution_role_arn: &str) -> String {
    format!(
        "The value of JobTimeoutMinutes in your project or job exceeds the MaxSessionDuration \
         set for role: {execution_role_arn}"
    )
}

/// The refusal a project earns whose `job_timeout_minutes` is longer than the session the
/// role `execution_role_arn` names admits, as the MESSAGE a Device Farm `ArgumentException`
/// states — or `None` when the timeout fits, and also when there is no IAM to ask.
pub async fn job_timeout_beyond_execution_role(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    execution_role_arn: &str,
    job_timeout_minutes: i32,
) -> Option<String> {
    let admitted = i64::from(session_seconds(ctx, region, execution_role_arn).await?);
    let requested = i64::from(job_timeout_minutes).saturating_mul(SECONDS_PER_MINUTE);
    (requested > admitted).then(|| job_timeout_beyond_session_message(execution_role_arn))
}

/// How many seconds of session the role `execution_role_arn` names admits: the
/// `MaxSessionDuration` IAM reports for it, or IAM's own default where IAM answered that the
/// account holds no such role, or where the role it reported raised none.
///
/// `None` when nothing was learned — the value names no role at all, there is no IAM to ask,
/// or the answer could not be read — so no request is refused on silence.
async fn session_seconds(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    execution_role_arn: &str,
) -> Option<i32> {
    let name = role_name(execution_role_arn)?;
    let answer = ::service_common::iam_client::iam_client(ctx, region)
        .get_role()
        .role_name(name)
        .send()
        .await;
    match answer {
        Ok(output) => Some(
            output
                .role()
                .and_then(::aws_sdk_iam::types::Role::max_session_duration)
                .unwrap_or(DEFAULT_ROLE_MAX_SESSION_DURATION_SECONDS),
        ),
        // IAM REFUSED the value as a role of the account: it holds no role under that name,
        // or the value is not one any role of the account could be named by at all. Either
        // way the account holds no such role, and a role nothing holds raised no session
        // duration, so IAM's default is the ceiling that applies.
        Err(error) if names_no_role_of_the_account(&error) => {
            Some(DEFAULT_ROLE_MAX_SESSION_DURATION_SECONDS)
        }
        Err(error) => {
            // Nothing was learned: this emulator failed to ASK rather than IAM reporting
            // anything about the role, which an emulator with no IAM mounted looks exactly
            // like from here. The attempt is reported rather than passed over in silence.
            ::tracing::warn!(
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the execution role a request named could not be resolved against IAM"
            );
            None
        }
    }
}

/// Whether `error` is IAM answering that the account holds no role the asked-about value
/// names.
///
/// Two answers say that: the modelled `NoSuchEntity` for a name the account holds no role
/// under, and a CLIENT refusal of the ask itself for a value no role of the account could be
/// named by — `GetRole`'s own `RoleName` is bounded, so a longer value names no role IAM can
/// hold and is refused before IAM looks one up. Every other answer is about the CALLER or
/// about IAM itself and establishes nothing.
fn names_no_role_of_the_account(
    error: &::aws_smithy_runtime_api::client::result::SdkError<
        ::aws_sdk_iam::operation::get_role::GetRoleError,
        ::aws_smithy_runtime_api::client::orchestrator::HttpResponse,
    >,
) -> bool {
    /// The status IAM refuses a value it cannot read as one of its role names with.
    const CLIENT_REFUSAL_STATUS: u16 = 400;

    error
        .as_service_error()
        .is_some_and(::aws_sdk_iam::operation::get_role::GetRoleError::is_no_such_entity_exception)
        || error
            .raw_response()
            .is_some_and(|response| response.status().as_u16() == CLIENT_REFUSAL_STATUS)
}

/// The name IAM holds the role an execution-role ARN names under: the last segment of the
/// ARN's `role/…` resource, so a role under a path (`:role/service-role/<name>`) resolves to
/// the name IAM holds it under.
///
/// `None` when the value names no IAM role at all. The account field is NOT read: a role of
/// another account is one this emulator's IAM holds no record of, which is an answer
/// [`session_seconds`] has a ceiling for, rather than a value there is nothing to ask about.
fn role_name(execution_role_arn: &str) -> Option<&str> {
    ::service_common::arn::resource_id_of_type(execution_role_arn, ROLE_RESOURCE_TYPE)?
        .split('/')
        .next_back()
        .filter(|name| !name.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the role an execution-role ARN names is the last segment of its `role/…`
    /// resource, whatever path it sits under; a value that names no role of that form names
    /// none at all.
    #[test]
    fn the_role_an_execution_role_arn_names_is_its_last_resource_segment() {
        let rows: [(&str, &str, Option<&str>); 7] = [
            (
                "a role at the account root",
                "arn:aws:iam::123456789012:role/DeviceFarmTestHost",
                Some("DeviceFarmTestHost"),
            ),
            (
                "a role under a path",
                "arn:aws:iam::123456789012:role/service-role/DeviceFarmTestHost",
                Some("DeviceFarmTestHost"),
            ),
            (
                "a role of another account",
                "arn:aws:iam::000000000000:role/Other",
                Some("Other"),
            ),
            (
                "an ARN with no role name behind the separator",
                "arn:aws:iam::123456789012:role/",
                None,
            ),
            (
                "an IAM entity of another type",
                "arn:aws:iam::123456789012:user/Someone",
                None,
            ),
            (
                "another vendor's ARN",
                "arn:aws:devicefarm:us-west-2:123456789012:project:abc",
                None,
            ),
            ("not an ARN at all", "DeviceFarmTestHost", None),
        ];

        for (case, value, expected) in rows {
            let read = role_name(value);
            assert_eq!(
                read, expected,
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
        }
    }

    /// RULE: the sentence names the role as the request spelled it and nothing else about
    /// the request.
    #[test]
    fn the_refusal_names_the_role_the_request_sent() {
        let role = "arn:aws:iam::000000000000:role/rrrrrrrrrrrr";
        let message = job_timeout_beyond_session_message(role);
        assert!(
            message.ends_with(&format!("set for role: {role}")),
            "expected the sentence to close with the role the request sent, got {message:?}"
        );
        assert!(
            message.starts_with("The value of JobTimeoutMinutes in your project or job exceeds"),
            "expected the fixed opening of the sentence, got {message:?}"
        );
    }
}
