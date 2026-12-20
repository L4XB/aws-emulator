// SPDX-License-Identifier: CC0-1.0

//! Bound filterIndex scans to Standard groups with all requested indexes.
//! See https://docs.aws.amazon.com/AmazonCloudWatch/latest/logs/CWL_QuerySyntax-FilterIndex.html
//! and https://docs.aws.amazon.com/AmazonCloudWatch/latest/logs/CloudWatchLogs-Field-Indexing.html.

use super::expression::{self, BinaryOp, Expr};
use super::{pipeline, ExecutionFailure, Plan, State};
use crate::state::{self, LogGroupRecord};

pub(super) fn fields(plan: &Plan) -> Result<Vec<String>, ExecutionFailure> {
    let Plan::Pipeline {
        dialect: pipeline::Dialect::LogsInsights,
        stages,
    } = plan
    else {
        return Ok(Vec::new());
    };
    stages
        .iter()
        .filter(|s| s.command.eq_ignore_ascii_case("filterindex"))
        .map(|s| {
            let operand = match expression::parse(&s.arguments).map_err(ExecutionFailure::new)? {
                Expr::Binary {
                    op: BinaryOp::Equal,
                    left,
                    ..
                } => left,
                Expr::In {
                    expr,
                    negated: false,
                    ..
                } => expr,
                _ => return Err(ExecutionFailure::new("filterIndex expects equality or IN")),
            };
            match *operand {
                Expr::Field(name) => Ok(name),
                _ => Err(ExecutionFailure::new("filterIndex expects a field")),
            }
        })
        .collect()
}

fn default_index(group: &LogGroupRecord, field: &str) -> bool {
    if matches!(
        field,
        "@logStream"
            | "@aws.region"
            | "@aws.account"
            | "@source.log"
            | "@data_source_name"
            | "@data_source_type"
            | "@data_format"
            | "traceId"
            | "severityText"
            | "attributes.session.id"
    ) {
        return true;
    }
    group.data_sources.iter().any(|source| {
        match (source.name.as_str(), source.source_type.as_deref()) {
            ("amazon_vpc", Some("flow")) => matches!(
                field,
                "action" | "logStatus" | "region" | "flowDirection" | "type"
            ),
            ("amazon_route53", Some("resolver_query")) => {
                matches!(field, "query_type" | "transport" | "rcode")
            }
            ("aws_waf", Some("access")) => matches!(field, "action" | "httpRequest.country"),
            ("aws_cloudtrail", Some("data" | "management")) => matches!(
                field,
                "eventSource"
                    | "eventName"
                    | "awsRegion"
                    | "userAgent"
                    | "errorCode"
                    | "eventType"
                    | "managementEvent"
                    | "readOnly"
                    | "eventCategory"
                    | "requestId"
            ),
            _ => false,
        }
    })
}

/// First eligible ingestion sequence. Default indexes do not depend on custom policies.
pub(super) fn first(store: &State, group: &LogGroupRecord, required: &[String]) -> Option<u64> {
    if required.is_empty() {
        return Some(0);
    }
    if group.log_group_class != state::INDEX_POLICY_LOG_GROUP_CLASS {
        return None;
    }
    let mut custom = required
        .iter()
        .filter(|field| !default_index(group, field))
        .peekable();
    if custom.peek().is_none() {
        return Some(0);
    }
    let (document, first) = state::effective_field_index(store, group)?;
    let fields = state::check_field_index_policy_document(document).ok()?;
    custom
        .all(|field| {
            fields.iter().any(|entry| {
                &entry.name == field && entry.index_type == state::FIELDS_ARRAY_INDEX_TYPE
            })
        })
        .then_some(first)
}
