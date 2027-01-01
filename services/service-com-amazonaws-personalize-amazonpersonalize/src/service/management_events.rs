// SPDX-License-Identifier: CC0-1.0

//! This front door's AUDIT leg: every call it serves — served and REFUSED alike — is a
//! management event of Amazon Personalize, recorded in the account's event history where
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
//! Two classes of call are deliberately NOT event history here:
//!
//! * a call this emulator has not implemented, which answers 501 and is dropped by the
//!   wrapper, because event history is the record of the calls an account's APIs actually
//!   served; and
//! * a request refused before any handler ran — a body the modelled request walk could not
//!   read — which reached no operation to be dispatched with its parameters.
//!
//! The two Amazon Personalize DATA-plane services (the event ingestion endpoint and the
//! inference runtime) are their own crates behind their own front doors and name no modelled
//! operation of this API, so nothing they serve is recorded here.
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
/// event's `source` is derived from (`aws.personalize`,
/// [`service_common::api_call_events::event_source_of`]).
///
/// Amazon Personalize names itself `personalize` everywhere: the endpoint prefix, the signing
/// name and the ARN namespace this model declares
/// (`smithy_query(query="service_info")` -> `endpointPrefix: personalize`), and so also the
/// `<prefix>.amazonaws.com` form CloudTrail stamps on a record of one of its calls.
pub const EVENT_SOURCE: &str = "personalize.amazonaws.com";

/// The request members this service's records carry the redaction literal for instead of the
/// value the caller sent: every member whose value is one this model declares `@sensitive`.
///
/// Three shapes carry the trait (`smithy_query(query="shape")`): a FILTER EXPRESSION
/// (`FilterExpression`, reached through `CreateFilter$filterExpression` and `Filter`), and both
/// halves of a TAG (`TagKey` and `TagValue`, reached through the `Tag` that rides `TagResource`
/// and every create that takes one). The set is by member NAME, so the LIST member that carries
/// tag keys on their own is named too (`UntagResource$tagKeys` -> `TagKeys`, whose element shape
/// is that same `TagKey`): a list is withheld whole, since naming only the element's shape would
/// leave a request that carries the keys without a `Tag` around them recorded verbatim.
///
/// A value held at one of these is replaced before anything is stored, so neither the expression
/// nor the tag text a caller sent is retrievable from event history.
pub const SENSITIVE_MEMBERS: &[&str] = &["filterExpression", "tagKey", "tagKeys", "tagValue"];

/// What this service contributes to the record of each call it serves.
///
/// Holds the shared engine — the record goes into the log that engine carries, the one
/// CloudTrail's `LookupEvents` reads — so it is generic over the engine type exactly as the
/// service is.
pub struct PersonalizeAudit<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> PersonalizeAudit<Eng> {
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

impl<Eng: Send + Sync + 'static> AuditedService for PersonalizeAudit<Eng> {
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
        // this service reads it: a schema, a dataset group and a campaign are one account's in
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
/// service speaks `awsJson1_1` (`smithy_query(query="service_info")` -> the one protocol
/// `awsJson1_1`), whose errors carry the fault shape in the body's `__type` rather than in a
/// header — the same value the generated per-operation shim passes, so a refusal raised ahead
/// of a handler reads exactly as it did before.
const JSON_ENVELOPE: PreDispatchProtocol<'static> = PreDispatchProtocol::Json {
    content_type: "application/x-amz-json-1.1",
    // The awsJson families convey the error type in the body's `__type`, not in a header.
    errortype_header: false,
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
/// EVERY one is here — the 71 operations `smithy_query(query="list_operations")` lists, one
/// file per operation in `src/ops/` — because the recording is the SERVICE's and not one
/// operation's; the table is what the service's definition routes from, so a key missing from
/// it would be a request this service could no longer serve at all.
///
/// This model declares no `@readonly` operation, so the kind per row is the operation's own
/// documented semantics: `reports` for the `Describe*` / `Get*` / `List*` readers, which
/// answer what the account holds and change none of it; `mutates` for every operation that
/// creates, deletes, tags, starts, stops or otherwise reconfigures something the account then
/// holds.
pub fn audited_table<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let recorder = Arc::new(PersonalizeAudit::new(Arc::clone(engine)));
    let mut table = AuditedTable::new(recorder, JSON_ENVELOPE);
    audited!(
        table, engine,
        create_batch_inference_job::CreateBatchInferenceJob => mutates,
        create_batch_segment_job::CreateBatchSegmentJob => mutates,
        create_campaign::CreateCampaign => mutates,
        create_data_deletion_job::CreateDataDeletionJob => mutates,
        create_dataset::CreateDataset => mutates,
        create_dataset_export_job::CreateDatasetExportJob => mutates,
        create_dataset_group::CreateDatasetGroup => mutates,
        create_dataset_import_job::CreateDatasetImportJob => mutates,
        create_event_tracker::CreateEventTracker => mutates,
        create_filter::CreateFilter => mutates,
        create_metric_attribution::CreateMetricAttribution => mutates,
        create_recommender::CreateRecommender => mutates,
        create_schema::CreateSchema => mutates,
        create_solution::CreateSolution => mutates,
        create_solution_version::CreateSolutionVersion => mutates,
        delete_campaign::DeleteCampaign => mutates,
        delete_dataset::DeleteDataset => mutates,
        delete_dataset_group::DeleteDatasetGroup => mutates,
        delete_event_tracker::DeleteEventTracker => mutates,
        delete_filter::DeleteFilter => mutates,
        delete_metric_attribution::DeleteMetricAttribution => mutates,
        delete_recommender::DeleteRecommender => mutates,
        delete_schema::DeleteSchema => mutates,
        delete_solution::DeleteSolution => mutates,
        describe_algorithm::DescribeAlgorithm => reports,
        describe_batch_inference_job::DescribeBatchInferenceJob => reports,
        describe_batch_segment_job::DescribeBatchSegmentJob => reports,
        describe_campaign::DescribeCampaign => reports,
        describe_data_deletion_job::DescribeDataDeletionJob => reports,
        describe_dataset::DescribeDataset => reports,
        describe_dataset_export_job::DescribeDatasetExportJob => reports,
        describe_dataset_group::DescribeDatasetGroup => reports,
        describe_dataset_import_job::DescribeDatasetImportJob => reports,
        describe_event_tracker::DescribeEventTracker => reports,
        describe_feature_transformation::DescribeFeatureTransformation => reports,
        describe_filter::DescribeFilter => reports,
        describe_metric_attribution::DescribeMetricAttribution => reports,
        describe_recipe::DescribeRecipe => reports,
        describe_recommender::DescribeRecommender => reports,
        describe_schema::DescribeSchema => reports,
        describe_solution::DescribeSolution => reports,
        describe_solution_version::DescribeSolutionVersion => reports,
        get_solution_metrics::GetSolutionMetrics => reports,
        list_batch_inference_jobs::ListBatchInferenceJobs => reports,
        list_batch_segment_jobs::ListBatchSegmentJobs => reports,
        list_campaigns::ListCampaigns => reports,
        list_data_deletion_jobs::ListDataDeletionJobs => reports,
        list_dataset_export_jobs::ListDatasetExportJobs => reports,
        list_dataset_groups::ListDatasetGroups => reports,
        list_dataset_import_jobs::ListDatasetImportJobs => reports,
        list_datasets::ListDatasets => reports,
        list_event_trackers::ListEventTrackers => reports,
        list_filters::ListFilters => reports,
        list_metric_attribution_metrics::ListMetricAttributionMetrics => reports,
        list_metric_attributions::ListMetricAttributions => reports,
        list_recipes::ListRecipes => reports,
        list_recommenders::ListRecommenders => reports,
        list_schemas::ListSchemas => reports,
        list_solution_versions::ListSolutionVersions => reports,
        list_solutions::ListSolutions => reports,
        list_tags_for_resource::ListTagsForResource => reports,
        start_recommender::StartRecommender => mutates,
        stop_recommender::StopRecommender => mutates,
        stop_solution_version_creation::StopSolutionVersionCreation => mutates,
        tag_resource::TagResource => mutates,
        untag_resource::UntagResource => mutates,
        update_campaign::UpdateCampaign => mutates,
        update_dataset::UpdateDataset => mutates,
        update_metric_attribution::UpdateMetricAttribution => mutates,
        update_recommender::UpdateRecommender => mutates,
        update_solution::UpdateSolution => mutates,
    );
    table.finish()
}
