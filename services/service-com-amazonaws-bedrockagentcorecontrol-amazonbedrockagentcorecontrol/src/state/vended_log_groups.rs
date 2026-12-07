// SPDX-License-Identifier: CC0-1.0

//! The one step this service provisions a CloudWatch Logs group it VENDS with.
//!
//! Several resources of this control plane are reported with a MANAGED log destination: the
//! service — not the client — owns the group, so a group named for the resource exists in the
//! caller's account from the served create onward and a client that reads the resource and
//! then reads its logs (`logs:DescribeLogGroups`, `logs:FilterLogEvents`) finds it there. The
//! runtime's group is named for the endpoint invocations land in
//! ([`super::runtime_logs`]); an online evaluation's results group is named for the
//! configuration whose results are written to it
//! ([`super::online_evaluation_configs::evaluation_results_log_group`]).
//!
//! What differs between them is the NAME; the provisioning is one step, so it is written once
//! here. The group is created through the emulator's OWN CloudWatch Logs service over the
//! in-process callback ([`smithy_server_runtime::OperationContext::callback`]), the way this
//! crate already resolves object storage and IAM, so no other service crate is named here.
//! Two consequences, both deliberate:
//!
//! * it is BEST EFFORT. A router that mounts this service WITHOUT CloudWatch Logs cannot
//!   provision anything, and its answer — the router's own `UnknownService` — says nothing
//!   about the caller's request, which asked for a resource and never for a log group. So a
//!   failure to provision is traced rather than failing a create whose resource is already
//!   recorded; the assembled emulator mounts every service crate in the workspace, and this
//!   crate's own suites mount the pair explicitly;
//! * it is IDEMPOTENT. A group already under that name is the group this resource's logs land
//!   in, so finding one is success: a replayed create (one carrying a `clientToken` that was
//!   already served) and a re-created id both adopt it instead of colliding. It is also what
//!   "An existing log group is used as-is; otherwise the service creates it" asks of a group
//!   the CALLER named (`smithy_query doc shape=CloudWatchOutputConfig member=logGroupName`).

/// Create `log_group` in the caller's account, so the group a resource of this service is
/// reported with is a group CloudWatch Logs reports.
///
/// Created with NO retention policy, which is what makes its events never expire: CloudWatch
/// Logs reports `retentionInDays` only for a group a retention policy was put on
/// (`logs:PutRetentionPolicy`), and this create puts none.
///
/// Best effort: a group that is already there is success, and anything else is traced. See
/// this module's header. Call it with NO state guard held — it awaits.
pub async fn vend_log_group(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    log_group: &str,
) {
    match logs_client(ctx, region)
        .create_log_group()
        .log_group_name(log_group)
        .send()
        .await
    {
        Ok(_) => {}
        // The group this resource's logs land in is there, which is all this step owes.
        Err(error)
            if error
                .as_service_error()
                .is_some_and(|service| service.is_resource_already_exists_exception()) => {}
        Err(error) => {
            ::tracing::warn!(
                %log_group,
                %region,
                detail = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the vended log group could not be created, so a client that reads it will not \
                 find it",
            );
        }
    }
}

/// The CloudWatch Logs client this service vends a group through: the in-process callback into
/// this same emulator, at the endpoint of the REQUEST's own Region, so the group lands where
/// the resource's ARN says the resource is.
fn logs_client(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> ::aws_sdk_cloudwatchlogs::Client {
    let config = ::aws_sdk_cloudwatchlogs::Config::builder()
        .behavior_version(::aws_sdk_cloudwatchlogs::config::BehaviorVersion::latest())
        .http_client(ctx.callback().http_client())
        .credentials_provider(ctx.callback().aws_credentials_provider())
        .region(::aws_sdk_cloudwatchlogs::config::Region::new(
            region.to_string(),
        ))
        .endpoint_url(format!("https://logs.{region}.amazonaws.com"))
        // The transport is in-process: there is nothing to retry, time out or watch for a
        // stalled stream, and each of those would need a sleep implementation this client
        // is not given. The same goes for caching the identity: the credentials are handed
        // over directly.
        .retry_config(::aws_sdk_cloudwatchlogs::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_cloudwatchlogs::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_cloudwatchlogs::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_cloudwatchlogs::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    ::aws_sdk_cloudwatchlogs::Client::from_conf(config)
}
