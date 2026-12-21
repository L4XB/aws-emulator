// SPDX-License-Identifier: CC0-1.0

//! Deliver individual IoT action results and error reports to an existing log group.
//!
//! https://docs.aws.amazon.com/iot/latest/developerguide/cloudwatch-logs-rule-action.html
//! The non-batch contract admits a plain UTF-8 message. Batch input has its own
//! timestamped event format and must never fall back to a single event.

use super::{
    role_bars_action, role_refusal, Attempt, Failure, IamState, Parameters, SERVICE_PRINCIPAL,
};
use crate::ops::types::CloudwatchLogsAction;

fn failure(group: &str, message: impl Into<String>) -> Failure {
    Failure {
        failed_action: "CloudwatchLogsAction",
        failed_resource: group.to_string(),
        error_message: message.into(),
    }
}

/// Render the group against the original publication and deliver the selected bytes.
/// The group must already exist and the action role must authorize the delivery.
pub(super) async fn deliver(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    iam: Option<&::engine::ServiceState<IamState>>,
    rule_name: &str,
    parameters: &Parameters,
    action: &CloudwatchLogsAction,
    message: &[u8],
) -> Result<Attempt, Failure> {
    if action.batch_mode.unwrap_or(false) {
        return Ok(Attempt::NotAttempted);
    }
    let Some(group) = parameters.rendered(&action.log_group_name) else {
        return Ok(Attempt::NotAttempted);
    };
    let stream = format!("iot/{rule_name}");
    let arn = ::emulator_server::emulator_arn("logs", region, &format!("log-group:{group}"));
    let group_resource = format!("{arn}:*");
    let stream_resource = format!("{arn}:log-stream:{stream}");
    let Some(iam) = iam else {
        return Ok(Attempt::NotAttempted);
    };
    {
        let store = iam.lock();
        if !store.roles.values().any(|r| r.arn == action.role_arn) {
            return Err(failure(&group, "The log delivery role does not exist"));
        }
        for (operation, resource) in [
            ("logs:DescribeLogStreams", &group_resource),
            ("logs:CreateLogStream", &stream_resource),
            ("logs:PutLogEvents", &stream_resource),
        ] {
            if role_bars_action(
                &store,
                &action.role_arn,
                SERVICE_PRINCIPAL,
                operation,
                resource,
            ) {
                return Err(failure(
                    &group,
                    role_refusal(&action.role_arn, operation, resource),
                ));
            }
        }
    }
    let record = ::std::str::from_utf8(message)
        .map_err(|_| failure(&group, "The log event must be valid UTF-8"))?;
    if ::service_common::cloudwatch_logs::delivered_into_held_group(
        ctx,
        region,
        &group,
        &stream,
        &[record.to_string()],
    )
    .await
    {
        Ok(Attempt::Carried)
    } else {
        Err(failure(
            &group,
            "Could not deliver the event to the configured log group",
        ))
    }
}
