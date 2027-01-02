// SPDX-License-Identifier: CC0-1.0

//! This front door's AUDIT leg: every call it serves — served and REFUSED alike — is a
//! management event of IoT SiteWise, recorded in the account's event history where
//! CloudTrail's `LookupEvents` reads it, and published from that same record onto the
//! account's default event bus while a trail of the Region is logging management calls.
//!
//! Every control-plane API call of an account is a management event — event history holds the
//! management calls of every service whether or not a trail exists, read-only calls included —
//! which makes the recording a property of SERVING a call and not of any one operation. So it
//! is not written per handler: an operation that records its own call records the same facts
//! as its neighbour, and an operation nobody remembered to edit records nothing at all. The
//! shared wrapper ([`service_common::audited_operation`]) is handed the deserialized input
//! before the handler runs, the handler's own `Result` after, and the rendered response last,
//! and this module is only what THIS service contributes to each record:
//!
//! * its `eventSource` ([`EVENT_SOURCE`]);
//! * the Region the call was signed for and the account it was served for;
//! * the request members whose values its records WITHHOLD ([`SENSITIVE_MEMBERS`]); and
//! * which operations REPORT state and which CHANGE it — the one fact a record cannot read
//!   off a request, so it is stated per operation in [`audited_table`].
//!
//! The table below is the one this service's definition ROUTES from
//! ([`AuditedDefinition`]), so every request that resolves a modelled operation of this
//! service is served by a path that records it.
//!
//! Three classes of call are deliberately NOT event history here:
//!
//! * a call this emulator has not implemented, which answers 501 and is dropped by the
//!   wrapper, because event history is the record of the calls an account's APIs actually
//!   served;
//! * a request refused before any handler ran — a body the modelled request walk could not
//!   read, and a request naming an operation this service's endpoint publishes no route for
//!   ([`super::unserved_operations`]) — which reached no operation to be dispatched with its
//!   parameters; and
//! * `InvokeAssistant`, whose output is a `@streaming` event-stream union and which therefore
//!   has no `impl Operation` at all (the typed seam the recorder is handed its input and its
//!   result at): it is served from this service's `Service::override_operation` seam through the
//!   hand-authored event-stream route, outside this table.
//!
//! # What bounds the recording
//!
//! Every served call appends ONE record to the account's log, so the log is a store a caller
//! can grow per request. It is not this module's to bound and it is bounded where it lives:
//! `service_common::management_events` caps it twice over on its WRITE path — by count and by
//! the age window `LookupEvents` serves — so a caller looping on any call of this service
//! cannot grow it without end.

use std::sync::Arc;

use service_common::audited_operation::{AuditedService, AuditedTable};
use service_common::management_events::{ManagementEventLog, RecordedSession, ServedApiCall};
use smithy_server_runtime::{OperationContext, OperationRoutingTable, PreDispatchProtocol};

/// This service's model-derived half, routing through the AUDITED operations — the shared
/// wrapper every recording service uses, re-exported under the name this crate holds it by.
pub use service_common::audited_operation::AuditedDefinition;

/// The `eventSource` every record of this service carries, and the value the published
/// event's `source` is derived from (`aws.iotsitewise`,
/// [`service_common::api_call_events::event_source_of`]).
///
/// IoT SiteWise names itself `iotsitewise` everywhere: the endpoint prefix, the signing name
/// and the ARN namespace this model declares, and the `cloudTrailEventSource` it states
/// outright (`smithy_query(query="service_info")` -> `endpointPrefix: iotsitewise`,
/// `cloudTrailEventSource: iotsitewise.amazonaws.com`).
pub const EVENT_SOURCE: &str = "iotsitewise.amazonaws.com";

/// The request members this service's records carry the redaction literal for instead of the
/// value the caller sent: every member whose value this model declares `@sensitive`.
///
/// Three shapes carry the trait and they are reached through two member names: the STATEMENT a
/// query or a search submits (`QueryStatement` on `ExecuteQuery$queryStatement`, `QueryString`
/// on `StartQuery$queryStatement` and `SearchQueryStatement` on `StartSearch$queryStatement`),
/// and the MESSAGE sent to the assistant (`MessageInput` on `InvokeAssistant$message`). The set
/// is by member NAME, so it holds for every operation and every nested shape carrying a member
/// of that name; a value held at one of them is replaced before anything is stored, so neither
/// the statement nor the message text a caller sent is retrievable from event history.
pub const SENSITIVE_MEMBERS: &[&str] = &["message", "queryStatement"];

/// What this service contributes to the record of each call it serves.
///
/// Holds the shared engine — the record goes into the log that engine carries, the one
/// CloudTrail's `LookupEvents` reads — so it is generic over the engine type exactly as the
/// service is.
pub struct IoTSiteWiseAudit<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> IoTSiteWiseAudit<Eng> {
    /// Build the recorder from the shared engine.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }

    /// The account's log in that engine, or `None` for an engine that carries none.
    ///
    /// The SHARED reading ([`service_common::on_behalf_of_calls::management_event_log`]), so a
    /// call recorded here lands in the very log CloudTrail's own reader holds.
    fn log(&self) -> Option<::engine::ServiceState<ManagementEventLog>> {
        ::service_common::on_behalf_of_calls::management_event_log(&*self.engine)
    }
}

impl<Eng: Send + Sync + 'static> AuditedService for IoTSiteWiseAudit<Eng> {
    fn record(
        &self,
        call: ServedApiCall,
        answered_as: &str,
    ) -> Option<::service_common::api_call_events::DeliveredApiCall> {
        let Some(log) = self.log() else {
            // Not silent: an unrecorded call leaves no trace in event history by
            // definition, so it leaves one here instead.
            ::tracing::warn!(
                operation = call.event_name,
                "the engine carries no management-event log: the call was served unrecorded"
            );
            return None;
        };
        // The record, and the event the account's CloudTrail fans out for it while a trail of
        // the Region is logging calls of its kind; publishing it is the wrapper's. The guard
        // is BOUND rather than used as a temporary: a local is released before the handle it
        // borrows, which a temporary at the end of this block would not be.
        let mut recording = log.lock();
        recording.record_delivered(call, ::std::time::SystemTime::now(), answered_as.to_string())
    }

    fn event_source(&self) -> &'static str {
        EVENT_SOURCE
    }

    fn region(&self, ctx: &OperationContext<'_>) -> String {
        // The Region the call was served in, read off the request the way every handler of
        // this service reads it: an asset model, an asset and a gateway are one account's in
        // one Region, so a record belongs to the Region its call was signed for.
        crate::state::request_region(ctx.parts())
    }

    fn account_id(&self) -> String {
        ::engine::emulator_account_id().to_string()
    }

    // `resources` is the shared recorder's default: none. The pairs CloudTrail reports in an
    // event's `Resources` name a resource by ARN, and a record naming a resource nothing
    // resolved would be reported to a lookup by `ResourceName` as fact — so a record of a call
    // to this service carries the call, its parameters and its outcome, and no resource list.

    fn sensitive_members(&self) -> &'static [&'static str] {
        SENSITIVE_MEMBERS
    }

    fn recorded_session(&self, access_key_id: &str) -> Option<RecordedSession> {
        // The account's own session directory, so a call made with a role session is recorded
        // as that session — and as the role that issued it: the shared store the minting
        // service wrote it to.
        ::service_common::on_behalf_of_calls::session_audit_directory(&*self.engine)
            .and_then(|directory| directory.lock().session(access_key_id).cloned())
    }
}

/// The envelope a pre-dispatch failure of one of this service's operations renders in: this
/// service speaks `restJson1` (`smithy_query(query="service_info")` -> the one protocol
/// `restJson1`), which is the same value the generated per-operation shim passes.
const RESTJSON_ENVELOPE: PreDispatchProtocol<'static> = PreDispatchProtocol::Json {
    content_type: "application/json",
    // restJson1 is the one protocol family that resolves an error shape from
    // `x-amzn-errortype`.
    errortype_header: true,
};

/// Serve one operation of this service audited, as a call of the stated kind: `reports` for an
/// operation that only REPORTS state, `mutates` for one that CHANGES what the account holds —
/// which is the event's `readOnly`, and what a lookup can filter on.
///
/// The kind per row names the shared table's own method for it ([`AuditedTable::reports`] /
/// [`AuditedTable::mutates`]), so nothing about what a kind means is restated here.
macro_rules! audited {
    (
        $table:expr, $engine:expr,
        $( $module:ident :: $operation:ident => $kind:ident ),* $(,)?
    ) => {{
        $(
            $table.$kind(
                crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
            );
        )*
    }};
}

/// Every modelled operation of this service, each constructed from the shared engine and
/// served behind the audit recorder.
///
/// EVERY one is here but `InvokeAssistant` — the 151 operations
/// `smithy_query(query="list_operations")` lists, one file per operation in `src/ops/`, less
/// the one that has no `impl Operation` to wrap (see this module's docs) — because the
/// recording is the SERVICE's and not one operation's; the table is what the service's
/// definition routes from, so a key missing from it would be a request this service could no
/// longer serve at all.
///
/// The kind per row is the operation's own documented semantics: `reports` for the
/// `Describe*` / `Get*` / `List*` / `BatchGet*` readers and for `ExecuteQuery`, which answer
/// what the account holds and change none of it; `mutates` for every operation that creates,
/// deletes, associates, tags, writes property values, starts, cancels or otherwise
/// reconfigures something the account then holds — `StartQuery` and `StartSearch` among them,
/// since each hands out a query or a search the account then holds and reads back.
pub fn audited_table<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let recorder = Arc::new(IoTSiteWiseAudit::new(Arc::clone(engine)));
    let mut table = AuditedTable::new(recorder, RESTJSON_ENVELOPE);
    audited!(
        table, engine,
        associate_assets::AssociateAssets => mutates,
        associate_time_series_to_asset_property::AssociateTimeSeriesToAssetProperty => mutates,
        batch_associate_data_segments_to_dataset::BatchAssociateDataSegmentsToDataset => mutates,
        batch_associate_project_assets::BatchAssociateProjectAssets => mutates,
        batch_delete_dataset_data_segments::BatchDeleteDatasetDataSegments => mutates,
        batch_disassociate_data_segments_from_dataset::BatchDisassociateDataSegmentsFromDataset => mutates,
        batch_disassociate_project_assets::BatchDisassociateProjectAssets => mutates,
        batch_get_asset_property_aggregates::BatchGetAssetPropertyAggregates => reports,
        batch_get_asset_property_value::BatchGetAssetPropertyValue => reports,
        batch_get_asset_property_value_history::BatchGetAssetPropertyValueHistory => reports,
        batch_put_asset_property_value::BatchPutAssetPropertyValue => mutates,
        cancel_enrichment_job::CancelEnrichmentJob => mutates,
        cancel_pipeline_execution::CancelPipelineExecution => mutates,
        cancel_query::CancelQuery => mutates,
        create_access_policy::CreateAccessPolicy => mutates,
        create_application::CreateApplication => mutates,
        create_asset::CreateAsset => mutates,
        create_asset_model::CreateAssetModel => mutates,
        create_asset_model_composite_model::CreateAssetModelCompositeModel => mutates,
        create_bulk_import_job::CreateBulkImportJob => mutates,
        create_computation_model::CreateComputationModel => mutates,
        create_dashboard::CreateDashboard => mutates,
        create_dataset::CreateDataset => mutates,
        create_dataset_export_job::CreateDatasetExportJob => mutates,
        create_enrichment_job::CreateEnrichmentJob => mutates,
        create_gateway::CreateGateway => mutates,
        create_pipeline::CreatePipeline => mutates,
        create_portal::CreatePortal => mutates,
        create_project::CreateProject => mutates,
        create_task::CreateTask => mutates,
        create_workspace::CreateWorkspace => mutates,
        delete_access_policy::DeleteAccessPolicy => mutates,
        delete_application::DeleteApplication => mutates,
        delete_asset::DeleteAsset => mutates,
        delete_asset_model::DeleteAssetModel => mutates,
        delete_asset_model_composite_model::DeleteAssetModelCompositeModel => mutates,
        delete_asset_model_interface_relationship::DeleteAssetModelInterfaceRelationship => mutates,
        delete_computation_model::DeleteComputationModel => mutates,
        delete_dashboard::DeleteDashboard => mutates,
        delete_dataset::DeleteDataset => mutates,
        delete_gateway::DeleteGateway => mutates,
        delete_pipeline::DeletePipeline => mutates,
        delete_pipeline_execution_artifacts::DeletePipelineExecutionArtifacts => mutates,
        delete_portal::DeletePortal => mutates,
        delete_project::DeleteProject => mutates,
        delete_task::DeleteTask => mutates,
        delete_time_series::DeleteTimeSeries => mutates,
        delete_workspace::DeleteWorkspace => mutates,
        describe_access_policy::DescribeAccessPolicy => reports,
        describe_action::DescribeAction => reports,
        describe_application::DescribeApplication => reports,
        describe_asset::DescribeAsset => reports,
        describe_asset_composite_model::DescribeAssetCompositeModel => reports,
        describe_asset_model::DescribeAssetModel => reports,
        describe_asset_model_composite_model::DescribeAssetModelCompositeModel => reports,
        describe_asset_model_interface_relationship::DescribeAssetModelInterfaceRelationship => reports,
        describe_asset_property::DescribeAssetProperty => reports,
        describe_bulk_import_job::DescribeBulkImportJob => reports,
        describe_computation_model::DescribeComputationModel => reports,
        describe_computation_model_execution_summary::DescribeComputationModelExecutionSummary => reports,
        describe_dashboard::DescribeDashboard => reports,
        describe_dataset::DescribeDataset => reports,
        describe_dataset_export_job::DescribeDatasetExportJob => reports,
        describe_default_encryption_configuration::DescribeDefaultEncryptionConfiguration => reports,
        describe_enrichment_job::DescribeEnrichmentJob => reports,
        describe_execution::DescribeExecution => reports,
        describe_gateway::DescribeGateway => reports,
        describe_gateway_capability_configuration::DescribeGatewayCapabilityConfiguration => reports,
        describe_logging_options::DescribeLoggingOptions => reports,
        describe_pipeline::DescribePipeline => reports,
        describe_pipeline_execution::DescribePipelineExecution => reports,
        describe_portal::DescribePortal => reports,
        describe_project::DescribeProject => reports,
        describe_query::DescribeQuery => reports,
        describe_search::DescribeSearch => reports,
        describe_storage_configuration::DescribeStorageConfiguration => reports,
        describe_task::DescribeTask => reports,
        describe_time_series::DescribeTimeSeries => reports,
        describe_workspace::DescribeWorkspace => reports,
        disassociate_assets::DisassociateAssets => mutates,
        disassociate_time_series_from_asset_property::DisassociateTimeSeriesFromAssetProperty => mutates,
        execute_action::ExecuteAction => mutates,
        execute_query::ExecuteQuery => reports,
        get_asset_property_aggregates::GetAssetPropertyAggregates => reports,
        get_asset_property_value::GetAssetPropertyValue => reports,
        get_asset_property_value_history::GetAssetPropertyValueHistory => reports,
        get_capture_data::GetCaptureData => reports,
        get_interpolated_asset_property_values::GetInterpolatedAssetPropertyValues => reports,
        get_query_results::GetQueryResults => reports,
        get_search_results::GetSearchResults => reports,
        list_access_policies::ListAccessPolicies => reports,
        list_actions::ListActions => reports,
        list_applications::ListApplications => reports,
        list_asset_model_composite_models::ListAssetModelCompositeModels => reports,
        list_asset_model_properties::ListAssetModelProperties => reports,
        list_asset_models::ListAssetModels => reports,
        list_asset_properties::ListAssetProperties => reports,
        list_asset_relationships::ListAssetRelationships => reports,
        list_assets::ListAssets => reports,
        list_associated_assets::ListAssociatedAssets => reports,
        list_bulk_import_jobs::ListBulkImportJobs => reports,
        list_composition_relationships::ListCompositionRelationships => reports,
        list_computation_model_data_binding_usages::ListComputationModelDataBindingUsages => reports,
        list_computation_model_resolve_to_resources::ListComputationModelResolveToResources => reports,
        list_computation_models::ListComputationModels => reports,
        list_dashboards::ListDashboards => reports,
        list_dataset_data_segment_relationships::ListDatasetDataSegmentRelationships => reports,
        list_dataset_data_segments::ListDatasetDataSegments => reports,
        list_dataset_export_jobs::ListDatasetExportJobs => reports,
        list_datasets::ListDatasets => reports,
        list_enrichment_jobs::ListEnrichmentJobs => reports,
        list_executions::ListExecutions => reports,
        list_gateways::ListGateways => reports,
        list_interface_relationships::ListInterfaceRelationships => reports,
        list_pipeline_executions::ListPipelineExecutions => reports,
        list_pipelines::ListPipelines => reports,
        list_portals::ListPortals => reports,
        list_project_assets::ListProjectAssets => reports,
        list_projects::ListProjects => reports,
        list_queries::ListQueries => reports,
        list_searches::ListSearches => reports,
        list_tags_for_resource::ListTagsForResource => reports,
        list_tasks::ListTasks => reports,
        list_time_series::ListTimeSeries => reports,
        list_workspaces::ListWorkspaces => reports,
        put_asset_model_interface_relationship::PutAssetModelInterfaceRelationship => mutates,
        put_default_encryption_configuration::PutDefaultEncryptionConfiguration => mutates,
        put_logging_options::PutLoggingOptions => mutates,
        put_storage_configuration::PutStorageConfiguration => mutates,
        redrive_pipeline_execution::RedrivePipelineExecution => mutates,
        start_pipeline_execution::StartPipelineExecution => mutates,
        start_query::StartQuery => mutates,
        start_search::StartSearch => mutates,
        tag_resource::TagResource => mutates,
        untag_resource::UntagResource => mutates,
        update_access_policy::UpdateAccessPolicy => mutates,
        update_asset::UpdateAsset => mutates,
        update_asset_model::UpdateAssetModel => mutates,
        update_asset_model_composite_model::UpdateAssetModelCompositeModel => mutates,
        update_asset_property::UpdateAssetProperty => mutates,
        update_computation_model::UpdateComputationModel => mutates,
        update_dashboard::UpdateDashboard => mutates,
        update_dataset::UpdateDataset => mutates,
        update_gateway::UpdateGateway => mutates,
        update_gateway_capability_configuration::UpdateGatewayCapabilityConfiguration => mutates,
        update_pipeline::UpdatePipeline => mutates,
        update_portal::UpdatePortal => mutates,
        update_project::UpdateProject => mutates,
        update_task::UpdateTask => mutates,
        update_workspace::UpdateWorkspace => mutates,
    );
    table.finish()
}
