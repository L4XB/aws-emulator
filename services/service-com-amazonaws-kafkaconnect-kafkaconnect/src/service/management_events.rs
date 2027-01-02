// SPDX-License-Identifier: CC0-1.0

//! This front door's AUDIT leg: every call it serves — served and REFUSED alike — is a
//! management event of `kafkaconnect.amazonaws.com`, recorded in the account's event history
//! where CloudTrail's `LookupEvents` reads it, and published from that same record onto the
//! account's default event bus while a trail of the Region is logging management calls.
//!
//! Every control-plane API call of an account is a management event — event history holds the
//! management calls of every service whether or not a trail exists, read-only calls included —
//! which makes the recording a property of SERVING a call and not of any one operation. So it
//! is not written per handler: an operation that records its own call records the same facts as
//! its neighbour, and an operation nobody remembered to edit records nothing at all. The shared
//! wrapper ([`service_common::audited_operation`]) is handed the deserialized input before the
//! handler runs, the handler's own `Result` after, and the rendered response last, and this
//! module is only what THIS service contributes to each record:
//!
//! * its `eventSource` ([`EVENT_SOURCE`]);
//! * the Region the call was signed for and the account it was served for;
//! * the request members whose values its records WITHHOLD, and the mask it withholds them
//!   behind ([`SENSITIVE_MEMBERS`], [`RECORDED_MASK`]); and
//! * which operations REPORT state and which CHANGE it — the one fact a record cannot read off
//!   a request, so it is stated per operation in [`audited_table`].
//!
//! The table below is the one this service's definition ROUTES from
//! ([`AuditedDefinition`]), so every request that resolves a modelled operation of this service
//! is served by a path that records it — the two operations this service serves through
//! `Service::override_operation` included, since that seam hands back the row this very table
//! holds for them.
//!
//! Two classes of call are deliberately NOT event history here:
//!
//! * a call this emulator has not implemented, which answers 501 and is dropped by the wrapper,
//!   because event history is the record of the calls an account's APIs actually served; and
//! * a request refused before any handler ran — a body the modelled request walk could not
//!   read — which reached no operation to be dispatched with its parameters.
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
use service_common::management_events::{
    ManagementEventLog, RecordedSession, ServedApiCall, WithheldFromRecord,
};
use smithy_server_runtime::{OperationContext, OperationRoutingTable, PreDispatchProtocol};

/// This service's model-derived half, routing through the AUDITED operations — the shared
/// wrapper every recording service uses, re-exported under the name this crate holds it by.
pub use service_common::audited_operation::AuditedDefinition;

/// The `eventSource` every record of this service carries, and the value the published event's
/// `source` is derived from (`aws.kafkaconnect`,
/// [`service_common::api_call_events::event_source_of`]).
///
/// Model-derived: this service's shape states it itself
/// (`smithy_query(query="service_info")` -> `awsService.cloudTrailEventSource:
/// kafkaconnect.amazonaws.com`), which is also its endpoint prefix in the
/// `<prefix>.amazonaws.com` form CloudTrail stamps on every event.
pub const EVENT_SOURCE: &str = "kafkaconnect.amazonaws.com";

/// The literal this service's records carry in place of a withheld value.
///
/// MSK Connect masks a withheld parameter with three asterisks rather than with CloudTrail's
/// own sentence, which is the spelling a reader of this service's event history and of the
/// events published from it sees.
pub const RECORDED_MASK: &str = "***";

/// The request members this service's records carry [`RECORDED_MASK`] for instead of the value
/// the caller sent: the members this model declares `@sensitive`.
///
/// Model-derived and held by member NAME, so the set answers for every operation and every
/// nested shape that carries a member of that name:
///
/// * `propertiesFileContent` — the worker-configuration properties file, whose target shape
///   `__sensitiveString` carries the trait (`CreateWorkerConfiguration$propertiesFileContent`,
///   `WorkerConfigurationRevisionDescription$propertiesFileContent`);
/// * `connectorConfiguration` — a connector's own Kafka Connect settings, whose target shapes
///   `ConnectorConfiguration` / `ConnectorConfigurationUpdate` carry the trait on the MAP
///   (`CreateConnector$connectorConfiguration`, `UpdateConnector$connectorConfiguration`,
///   `DescribeConnector$connectorConfiguration`).
///
/// A value held at one of them is replaced before anything is stored, so no value this API
/// declares sensitive is retrievable from event history or from the events published off it.
pub const SENSITIVE_MEMBERS: &[&str] = &["connectorConfiguration", "propertiesFileContent"];

/// What this service contributes to the record of each call it serves.
///
/// Holds the shared engine — the record goes into the log that engine carries, the one
/// CloudTrail's `LookupEvents` reads — so it is generic over the engine type exactly as the
/// service is.
pub struct KafkaConnectAudit<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> KafkaConnectAudit<Eng> {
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

impl<Eng: Send + Sync + 'static> AuditedService for KafkaConnectAudit<Eng> {
    fn record(
        &self,
        call: ServedApiCall,
        answered_as: &str,
    ) -> Option<::service_common::api_call_events::DeliveredApiCall> {
        let Some(log) = self.log() else {
            // Not silent: an unrecorded call leaves no trace in event history by definition, so
            // it leaves one here instead.
            ::tracing::warn!(
                operation = call.event_name,
                "the engine carries no management-event log: the call was served unrecorded"
            );
            return None;
        };
        // The record, and the event the account's CloudTrail fans out for it while a trail of
        // the Region is logging calls of its kind; publishing it is the wrapper's. The guard is
        // BOUND rather than used as a temporary: a local is released before the handle it
        // borrows, which a temporary at the end of this block would not be.
        let mut recording = log.lock();
        recording.record_delivered(call, ::std::time::SystemTime::now(), answered_as.to_string())
    }

    fn event_source(&self) -> &'static str {
        EVENT_SOURCE
    }

    fn region(&self, ctx: &OperationContext<'_>) -> String {
        // The Region the call was served in, read off the request the way every handler of this
        // service reads it: a connector, a custom plugin and a worker configuration are one
        // account's in one Region, so a record belongs to the Region its call was signed for.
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

    fn withheld_from(&self, operation: &str) -> WithheldFromRecord<'static> {
        // The same set for every operation — each member name means the same thing wherever
        // this model carries it — behind this service's own mask ([`RECORDED_MASK`]).
        let _ = operation;
        WithheldFromRecord {
            redacted: SENSITIVE_MEMBERS,
            omitted: &[],
            redacted_as: Some(RECORDED_MASK),
        }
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

/// Every modelled operation of this service, each constructed from the shared engine and served
/// behind the audit recorder.
///
/// EVERY one is here — the 21 operations `smithy_query(query="list_operations")` lists, one file
/// per operation in `src/ops/` — because the recording is the SERVICE's and not one operation's;
/// the table is what the service's definition routes from, so a key missing from it would be a
/// request this service could no longer serve at all.
///
/// The kind per row is the MODEL's own: `reports` for each operation the model marks `@readonly`
/// (`smithy_query(query="operation", operation=…)` reports the trait for the five `Describe*` /
/// `List*` readers and for `ListTagsForResource`), `mutates` for every operation the model marks
/// it on none of — each of which creates, deletes, tags, pauses, restarts, resumes or otherwise
/// reconfigures something the account then holds.
pub fn audited_table<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let recorder = Arc::new(KafkaConnectAudit::new(Arc::clone(engine)));
    let mut table = AuditedTable::new(recorder, RESTJSON_ENVELOPE);
    audited!(
        table, engine,
        create_connector::CreateConnector => mutates,
        create_custom_plugin::CreateCustomPlugin => mutates,
        create_worker_configuration::CreateWorkerConfiguration => mutates,
        delete_connector::DeleteConnector => mutates,
        delete_custom_plugin::DeleteCustomPlugin => mutates,
        delete_worker_configuration::DeleteWorkerConfiguration => mutates,
        describe_connector::DescribeConnector => reports,
        describe_connector_operation::DescribeConnectorOperation => reports,
        describe_custom_plugin::DescribeCustomPlugin => reports,
        describe_worker_configuration::DescribeWorkerConfiguration => reports,
        list_connector_operations::ListConnectorOperations => reports,
        list_connectors::ListConnectors => reports,
        list_custom_plugins::ListCustomPlugins => reports,
        list_tags_for_resource::ListTagsForResource => reports,
        list_worker_configurations::ListWorkerConfigurations => reports,
        pause_connector::PauseConnector => mutates,
        restart_connector::RestartConnector => mutates,
        resume_connector::ResumeConnector => mutates,
        tag_resource::TagResource => mutates,
        untag_resource::UntagResource => mutates,
        update_connector::UpdateConnector => mutates,
    );
    table.finish()
}
