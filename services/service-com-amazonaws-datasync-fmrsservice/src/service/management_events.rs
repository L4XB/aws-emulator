// SPDX-License-Identifier: CC0-1.0

//! This front door's AUDIT leg: every call it serves — answered and REFUSED alike — is a
//! management event of `datasync.amazonaws.com`, recorded in the account's event history
//! where CloudTrail's `LookupEvents` reads it.
//!
//! Every control-plane API call of an account is a management event — event history holds
//! the management calls of every service whether or not a trail exists, read-only calls
//! included — which makes the recording a property of SERVING a call and not of any one
//! operation. So it is not written per handler: the shared wrapper
//! ([`service_common::audited_operation`]) is handed the deserialized input before the
//! handler runs, the handler's own `Result` after, and the rendered response last, and this
//! module is only what THIS service contributes to each record:
//!
//! * its `eventSource` ([`EVENT_SOURCE`]), which the model itself states
//!   (`smithy_query(query="service_info")` -> `awsService.cloudTrailEventSource`);
//! * the Region the call was served in and the account it was served for;
//! * the request members whose values its records WITHHOLD ([`SENSITIVE_MEMBERS`]);
//! * the session a call's temporary credential belongs to, so a call made with a role
//!   session is attributed to that session and to the role that issued it; and
//! * which operations REPORT state and which CHANGE it — the one fact a record cannot read
//!   off a request, so it is stated per operation in [`audited_table`].
//!
//! Every request this service claims for a modelled operation reaches that table, because it
//! is the routing table this service's definition answers with ([`AuditedDefinition`]) and
//! the table `Service::override_operation` resolves from — so no request can be served by a
//! path that records nothing. Each row is the audited operation served behind
//! [`super::refusal::StatingItsOwnRefusals`], with the audited call INSIDE, so this service
//! still words a refused request the way it words one and a record still reports the
//! operation's own input and outcome.
//!
//! A call this emulator has not implemented answers 501 and is NOT recorded: the wrapper
//! drops it, because event history is the record of the calls an account's APIs actually
//! served. Neither is a request refused before any handler ran — a body that does not
//! deserialize, a member outside a modelled constraint — which is answered without the typed
//! call a record is built from ever happening.
//!
//! # What bounds the recording
//!
//! Every served call appends ONE record to the account's log, so the log is a store a caller
//! can grow per request. It is not this module's to bound and it is bounded where it lives:
//! `service_common::management_events` caps it twice over on its WRITE path — by count and
//! by age, the window `LookupEvents` serves — so a caller looping on any call of this service
//! cannot grow it without end.

use std::sync::Arc;

use service_common::audited_operation::{AuditedService, AuditedTable, CallKind};
use service_common::management_events::{ManagementEventLog, RecordedSession, ServedApiCall};
use smithy_server_runtime::{OperationContext, OperationRoutingTable, PreDispatchProtocol};

use super::refusal::StatingItsOwnRefusals;

/// This service's model-derived half, routing through the AUDITED operations — the shared
/// wrapper every recording service uses, re-exported under the name this crate holds it by.
pub use service_common::audited_operation::AuditedDefinition;

/// The `eventSource` every record of this service carries.
///
/// The model's own answer and not a name assembled here:
/// `smithy_query(query="service_info")` reports
/// `awsService.cloudTrailEventSource: datasync.amazonaws.com` — the same
/// `<endpointPrefix>.amazonaws.com` form CloudTrail stamps on every event.
pub const EVENT_SOURCE: &str = "datasync.amazonaws.com";

/// The request members this service's records carry the redaction literal for instead of the
/// value the caller sent: every member whose target this model marks `@sensitive`.
///
/// Three member names, each the credential a storage location is reached with — the SAS token
/// of an Azure Blob container (`AzureBlobSasConfiguration$Token`), the secret key of an
/// object-storage server (`ObjectStorageSecretKey`) and the password of an SMB share
/// (`SmbPassword`) — reported by `smithy_query(query="shape",
/// shape="AzureBlobSasToken,ObjectStorageSecretKey,SmbPassword")` as `sensitive: true`.
///
/// The set holds MODELLED member names, so it answers for every operation and every nested
/// shape carrying a member of that name: the value on a create and the same value on the
/// matching update alike.
pub const SENSITIVE_MEMBERS: &[&str] = &["Password", "SecretKey", "Token"];

/// What this service contributes to the record of each call it serves.
///
/// Holds the shared engine — the record goes into the log that engine carries, the one
/// CloudTrail's `LookupEvents` reads — so it is generic over the engine type exactly as the
/// service is.
pub struct DataSyncAudit<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> DataSyncAudit<Eng> {
    /// Build the recorder from the shared engine.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }

    /// The account's log in that engine, or `None` for an engine that carries none.
    ///
    /// The SHARED reading ([`service_common::on_behalf_of_calls::management_event_log`]), so
    /// a call recorded here lands in the very log CloudTrail's own reader holds.
    fn log(&self) -> Option<::engine::ServiceState<ManagementEventLog>> {
        ::service_common::on_behalf_of_calls::management_event_log(&*self.engine)
    }
}

impl<Eng: Send + Sync + 'static> AuditedService for DataSyncAudit<Eng> {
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
        // The record, and the event the account's CloudTrail fans out for it while a trail
        // of the Region is logging calls of its kind; publishing it is the wrapper's. The
        // guard is BOUND rather than used as a temporary: a local is released before the
        // handle it borrows, which a temporary at the end of this block would not be.
        let mut recording = log.lock();
        recording.record_delivered(
            call,
            ::std::time::SystemTime::now(),
            answered_as.to_string(),
        )
    }

    fn event_source(&self) -> &'static str {
        EVENT_SOURCE
    }

    fn region(&self, ctx: &OperationContext<'_>) -> String {
        // The Region the call was served in, read off the request the way every handler of
        // this service reads it: an agent, a location and a task each live in the Region
        // their create was signed for, so a record belongs to that same Region.
        crate::state::request_region(ctx)
    }

    fn account_id(&self) -> String {
        ::engine::emulator_account_id().to_string()
    }

    fn sensitive_members(&self) -> &'static [&'static str] {
        SENSITIVE_MEMBERS
    }

    fn recorded_session(&self, access_key_id: &str) -> Option<RecordedSession> {
        // The account's own session directory, so a call made with a role session is
        // recorded as that session — and as the role that issued it: the shared store the
        // minting service wrote it to.
        ::service_common::on_behalf_of_calls::session_audit_directory(&*self.engine)
            .and_then(|directory| directory.lock().session(access_key_id).cloned())
    }

    // `resources` is the shared recorder's default: none. The pairs CloudTrail reports in an
    // event's `Resources` name a resource by ARN, and a record naming a resource nothing
    // resolved would be reported to a lookup by `ResourceName` as fact — so a record of a
    // call to this service carries the call, its parameters and its outcome, and no resource
    // list.
}

/// The envelope a pre-dispatch failure of one of this service's operations renders in when
/// nothing names the framing the request arrived in.
///
/// This model declares TWO protocols (`smithy_query(query="service_info")` -> `awsJson1_1`,
/// `rpcv2Cbor`), and which one carries a request is the REQUEST's to name — so the layer each
/// row is served behind renders a framework failure in the envelope of the protocol the
/// request is actually served in (`super::refusal::StatingItsOwnRefusals`), and this value is
/// never the one a served call's failure reaches the wire through. It is the table's
/// declared default, kept as the first protocol the model declares.
pub const JSON_ENVELOPE: PreDispatchProtocol<'static> = PreDispatchProtocol::Json {
    content_type: "application/x-amz-json-1.1",
    // The awsJson families convey the error type in the body's `__type`, not in a header.
    errortype_header: false,
};

/// The kind of call one row of [`audited_table`] states: `reports` for an operation that only
/// REPORTS state, `mutates` for one that CHANGES what the account holds — which is the
/// event's `readOnly`, and what a lookup can filter on.
///
/// The row's token names the shared table's own value for it ([`CallKind::Reporting`] /
/// [`CallKind::Mutating`]), so nothing about what a kind means is restated here.
macro_rules! call_kind {
    (reports) => {
        CallKind::Reporting
    };
    (mutates) => {
        CallKind::Mutating
    };
}

/// Serve one operation of this service audited, as a call of the stated kind, behind
/// [`StatingItsOwnRefusals`] — so every call of this service both records and words a refused
/// request the way this service words one.
macro_rules! audited {
    (
        $table:expr, $engine:expr,
        $( $module:ident :: $operation:ident => $kind:ident ),* $(,)?
    ) => {{
        $(
            $table.serve_behind(
                crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                call_kind!($kind),
                |audited, _envelope| StatingItsOwnRefusals::new(audited),
            );
        )*
    }};
}

/// Every modelled operation of this service, each constructed from the shared engine and
/// served behind the audit recorder.
///
/// EVERY one is here — the operations `smithy_query(query="list_operations")` lists — the
/// ones this emulator has not implemented included: a stub answers 501 and the wrapper
/// records nothing for it, so an operation implemented later is auditable the moment it
/// serves a call rather than when someone remembers to add it.
///
/// The kind per row is the operation's own documented semantics: `reports` for the
/// `Describe*` / `List*` readers, which answer what the account holds and change none of it;
/// `mutates` for every operation that creates, deletes, tags, reconfigures, starts or cancels
/// something the account then holds — `StartTaskExecution` and `CancelTaskExecution`
/// included, because each of them changes the execution the account holds for a task.
pub fn audited_table<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let recorder = Arc::new(DataSyncAudit::new(Arc::clone(engine)));
    let mut table = AuditedTable::new(recorder, JSON_ENVELOPE);
    audited!(
        table, engine,
        cancel_task_execution::CancelTaskExecution => mutates,
        create_agent::CreateAgent => mutates,
        create_location_azure_blob::CreateLocationAzureBlob => mutates,
        create_location_efs::CreateLocationEfs => mutates,
        create_location_fsx_lustre::CreateLocationFsxLustre => mutates,
        create_location_fsx_ontap::CreateLocationFsxOntap => mutates,
        create_location_fsx_open_zfs::CreateLocationFsxOpenZfs => mutates,
        create_location_fsx_windows::CreateLocationFsxWindows => mutates,
        create_location_hdfs::CreateLocationHdfs => mutates,
        create_location_nfs::CreateLocationNfs => mutates,
        create_location_object_storage::CreateLocationObjectStorage => mutates,
        create_location_s3::CreateLocationS3 => mutates,
        create_location_smb::CreateLocationSmb => mutates,
        create_task::CreateTask => mutates,
        delete_agent::DeleteAgent => mutates,
        delete_location::DeleteLocation => mutates,
        delete_task::DeleteTask => mutates,
        describe_agent::DescribeAgent => reports,
        describe_location_azure_blob::DescribeLocationAzureBlob => reports,
        describe_location_efs::DescribeLocationEfs => reports,
        describe_location_fsx_lustre::DescribeLocationFsxLustre => reports,
        describe_location_fsx_ontap::DescribeLocationFsxOntap => reports,
        describe_location_fsx_open_zfs::DescribeLocationFsxOpenZfs => reports,
        describe_location_fsx_windows::DescribeLocationFsxWindows => reports,
        describe_location_hdfs::DescribeLocationHdfs => reports,
        describe_location_nfs::DescribeLocationNfs => reports,
        describe_location_object_storage::DescribeLocationObjectStorage => reports,
        describe_location_s3::DescribeLocationS3 => reports,
        describe_location_smb::DescribeLocationSmb => reports,
        describe_task::DescribeTask => reports,
        describe_task_execution::DescribeTaskExecution => reports,
        list_agents::ListAgents => reports,
        list_locations::ListLocations => reports,
        list_tags_for_resource::ListTagsForResource => reports,
        list_task_executions::ListTaskExecutions => reports,
        list_tasks::ListTasks => reports,
        start_task_execution::StartTaskExecution => mutates,
        tag_resource::TagResource => mutates,
        untag_resource::UntagResource => mutates,
        update_agent::UpdateAgent => mutates,
        update_location_azure_blob::UpdateLocationAzureBlob => mutates,
        update_location_efs::UpdateLocationEfs => mutates,
        update_location_fsx_lustre::UpdateLocationFsxLustre => mutates,
        update_location_fsx_ontap::UpdateLocationFsxOntap => mutates,
        update_location_fsx_open_zfs::UpdateLocationFsxOpenZfs => mutates,
        update_location_fsx_windows::UpdateLocationFsxWindows => mutates,
        update_location_hdfs::UpdateLocationHdfs => mutates,
        update_location_nfs::UpdateLocationNfs => mutates,
        update_location_object_storage::UpdateLocationObjectStorage => mutates,
        update_location_s3::UpdateLocationS3 => mutates,
        update_location_smb::UpdateLocationSmb => mutates,
        update_task::UpdateTask => mutates,
        update_task_execution::UpdateTaskExecution => mutates,
    );
    table.finish()
}
