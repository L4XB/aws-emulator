// SPDX-License-Identifier: CC0-1.0

//! @op DescribeReplications
//! IMPLEMENTED for the pre-start inventory. A held serverless configuration has a
//! corresponding replication which has never been launched. StartReplication and
//! StopReplication remain unsupported. Do not synthesize progress or provisioned capacity.
//! The pinned provider reads this record by ARN before starting for the first time.
//! https://github.com/hashicorp/terraform-provider-aws/blob/v5.100.0/internal/service/dms/replication_config.go#L546-L565
//!
//! Provides details on replication progress by returning status information for one or more
//! provisioned DMS Serverless replications.
//!
//! ## Input
//!
//! * `Filters` (FilterList) — Filters applied to the replications. Valid filter names:
//!   replication-config-arn | replication-config-id
//! * `Marker` (String) — An optional pagination token provided by a previous request. If this
//!   parameter is specified, the response includes only records beyond the marker, up to the
//!   value specified by MaxRecords.
//! * `MaxRecords` (IntegerOptional) — The maximum number of records to include in the
//!   response. If more records exist than the specified MaxRecords value, a pagination token
//!   called a marker is included in the response so that the remaining results can be
//!   retrieved.
//!
//! ## Output
//!
//! * `Marker` (String) — An optional pagination token provided by a previous request. If this
//!   parameter is specified, the response includes only records beyond the marker, up to the
//!   value specified by MaxRecords.
//! * `Replications` (ReplicationList) — The replication descriptions.
//!
//! ## Errors
//!
//! * `ResourceNotFoundFault` (HTTP 400) — The resource could not be found.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `DescribeReplicationsError` enum is never produced.
smithy_macros::smithy_model!(
    "smithy-model/com-amazonaws-databasemigrationservice-amazondmsv20160101.json"
);

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `DescribeReplicationsError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.databasemigrationservice#DescribeReplications")]
#[derive(Debug)]
pub enum DescribeReplicationsErrorModeled {
    ResourceNotFoundFault(ResourceNotFoundFault),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::describe_replications::DescribeReplicationsError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type DescribeReplicationsError =
    crate::scaffolded::Scaffolded<DescribeReplicationsErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<DescribeReplicationsErrorModeled> for DescribeReplicationsError {
    fn from(modeled: DescribeReplicationsErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `DescribeReplications` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct DescribeReplications<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> DescribeReplications<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for DescribeReplications<Eng>
{
    type Input = DescribeReplicationsInput;
    type Output = DescribeReplicationsOutput;
    type Error = DescribeReplicationsError;

    const NAME: &'static str = "DescribeReplications";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::DESCRIBE_REPLICATIONS_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema =
        super::types::DESCRIBE_REPLICATIONS_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let state = crate::state::service_state(&*self.engine)
            .ok_or_else(|| crate::scaffolded::Scaffolded::validation("DMS state is unavailable"))?;
        let filters = input.filters.unwrap_or_default();
        crate::state::check_filter_names(
            &filters,
            &["replication-config-arn", "replication-config-id"],
        )?;
        let size = crate::state::page_size(input.max_records)?;
        let region = crate::state::request_region(ctx);
        let prefix = crate::state::dms_arn(&region, "replication-config", "");
        let store = state.lock();
        let matches: Vec<_> = store
            .ordered_replication_configs()
            .into_iter()
            .filter(|record| {
                record.arn.starts_with(&prefix)
                    && filters.iter().all(|f| {
                        let key = if f.name == "replication-config-arn" {
                            &record.arn
                        } else {
                            &record.identifier
                        };
                        f.values.contains(key)
                    })
            })
            .collect();
        if matches.is_empty() && !filters.is_empty() {
            return Err(DescribeReplicationsErrorModeled::ResourceNotFoundFault(
                ResourceNotFoundFault {
                    message: Some("No replications found matching provided filters".into()),
                },
            )
            .into());
        }
        let (page, marker) =
            crate::state::paginate(&matches, input.marker.as_ref(), size, |r| r.arn.as_str())
                .map_err(crate::scaffolded::Scaffolded::validation)?;
        let replications = matches[page]
            .iter()
            .map(|record| {
                let config = record.to_shape();
                // The only reachable state until an execution engine can accept a first start.
                // A ready configuration has no checkpoint, execution statistics or last stop.
                Replication {
                    replication_config_identifier: config.replication_config_identifier,
                    replication_config_arn: config.replication_config_arn,
                    source_endpoint_arn: config.source_endpoint_arn,
                    target_endpoint_arn: config.target_endpoint_arn,
                    replication_type: config.replication_type,
                    replication_create_time: config.replication_config_create_time,
                    replication_update_time: config.replication_config_update_time,
                    is_read_only: config.is_read_only,
                    status: Some("ready".to_owned()),
                    ..Default::default()
                }
            })
            .collect();
        Ok(DescribeReplicationsOutput {
            marker,
            replications: Some(replications),
        })
    }
}
